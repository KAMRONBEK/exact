use crate::PresenterRefusal;
use exact_core_plan::{
    vocab::{NodeType, PropId, StyleId},
    AdmissionSite, BindingKey,
};
use exact_plan::{BindingsId, BindingsRow, EventKind, Plan};
use std::collections::BTreeSet;

#[cfg(any(not(exact_core_product), exact_core_dynamic, exact_mac_table))]
pub fn appkit_workspace_refusal(
    plan: &Plan,
    table: &exact_core_plan::native_tables::WorkspaceTable,
) -> Option<PresenterRefusal> {
    if let Some(id) = table.unsupported_type_select(plan, true) {
        return Some(PresenterRefusal {
            sites: [AdmissionSite::Node(id)].into(),
            key: "prop.typeSelect".into(),
            message: "`-exact-type-select` needs the selection button in the workspace table."
                .into(),
            repair: "Use a row selection button with `press` and without `href`, or remove `-exact-type-select` and use visible search text.".into(),
        });
    }
    if table.columns.is_empty() {
        return None;
    }
    let id = table.unsupported_double_click(plan, true)?;
    Some(PresenterRefusal {
        sites: [AdmissionSite::Node(id)].into(),
        key: "handlers.event.dblclick".into(),
        message: "On macOS, `dblclick` needs the selection button in the workspace table.".into(),
        repair: "Use a row selection button with `press` and without `href`, or add an Open button outside the table."
            .into(),
    })
}

pub fn appkit_fill_keyframes(plan: &Plan) -> bool {
    crate::animation_bindings(plan)
        .any(|id| !all_stops(plan, &plan.binding(id), |s| s.background.is_none()))
}

pub fn appkit_scale_keyframes(plan: &Plan) -> bool {
    crate::animation_bindings(plan)
        .any(|id| !all_stops(plan, &plan.binding(id), |s| s.scale.is_none()))
}

/// Whether a keyframe scales each axis, or plays on a box whose own factors can differ.
pub fn appkit_scale_pairs(plan: &Plan) -> bool {
    crate::animation_bindings(plan)
        .any(|id| !all_stops(plan, &plan.binding(id), |s| !s.scales_axes()))
        || appkit_scale_keyframes(plan)
            && plan.bindings.unique_iter().any(|b| {
                let mut differ = false;
                b.is_style(StyleId::Scale)
                    && (!closed_factors(plan, &b, |[x, y]| differ |= x != y) || differ)
            })
}

/// Reads each value a box's `scale` can take. Returns false when one is computed.
fn closed_factors(plan: &Plan, binding: &BindingsRow, mut read: impl FnMut([f32; 2])) -> bool {
    exact_core_plan::binding_closed_values(plan, binding, |value| {
        if let Some(factors) = value
            .as_str()
            .and_then(exact_kernel_style::style::space::scale)
        {
            read(factors);
        }
        Some(())
    })
    .is_some()
}

/// Whether every keyframe that the binding can select passes `accepts`.
pub(crate) fn all_stops(
    plan: &Plan,
    binding: &BindingsRow,
    accepts: impl Fn(&exact_core_plan::paint::AnimStop) -> bool,
) -> bool {
    use exact_core_plan::Declaration;
    let supported = |d: &Declaration| match d {
        Declaration::EmptyAnim(_) => true,
        Declaration::KeyframeAnims(list) => (list.entries().iter())
            .flat_map(|entry| entry.stops.iter())
            .all(&accepts),
        _ => false,
    };
    let parse = crate::parse_style;
    if let Some(value) = exact_core_plan::literal_value(plan, binding) {
        return parse(plan, binding, &value).as_ref().is_some_and(supported);
    }
    exact_core_plan::guarded_forms::<{ crate::STYLE_CHOICES }>(plan, binding, parse)
        .is_some_and(|forms| forms.iter().all(|(_, d)| supported(d)))
}

pub fn uikit_vertical_refusals(plan: &Plan) -> impl Iterator<Item = PresenterRefusal> + '_ {
    vertical_refusals(plan, "iOS")
}

fn vertical_refusals<'a>(
    plan: &'a Plan,
    host: &'static str,
) -> impl Iterator<Item = PresenterRefusal> + 'a {
    [
        (
            StyleId::UserSelect,
            "requires `user-select` on the vertical paragraph itself",
            "Move `user-select` from the ancestor or run to the `text` with `writing-mode`.",
        ),
        (
            StyleId::TextDecorationLine,
            "cannot apply `text-decoration` to vertical text",
            "Remove `text-decoration` or omit `writing-mode` for horizontal text.",
        ),
    ]
    .into_iter()
    .filter_map(move |(style, message, repair)| {
        let sites = vertical_conflicts(plan, style);
        (!sites.is_empty()).then(|| PresenterRefusal {
            key: format!("style.{}", style.name()),
            message: format!("{host} {message}"),
            repair: repair.into(),
            sites,
        })
    })
}

fn vertical_conflicts(plan: &Plan, style: StyleId) -> BTreeSet<AdmissionSite> {
    use exact_plan::NodesId;

    let mut sites = BTreeSet::new();
    if !plan
        .bindings
        .unique_iter()
        .any(|b| b.is_style(StyleId::WritingMode))
    {
        return sites;
    }
    let mut cache = Default::default();
    let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(plan, &mut cache);
    let mode = |id| {
        plan.node(id).bindings.iter().find(|&key| {
            let b = plan.binding(key);
            b.is_style(StyleId::WritingMode)
                && b.direct_text(plan).is_none_or(|word| word == "vertical-rl")
        })
    };
    let applies = |id| {
        plan.node(id).bindings.iter().any(|key| {
            let b = plan.binding(key);
            b.is_style(style) && b.direct_text(plan) != Some("none")
        })
    };
    for (i, node) in plan.nodes.iter().enumerate() {
        let id = NodesId(i as u32);
        if let Some(key) = mode(id) {
            if (style != StyleId::UserSelect && applies(id))
                || mounts.ancestors(&node).into_iter().any(applies)
            {
                sites.insert(AdmissionSite::Binding(key));
            }
        } else if node.node_type == NodeType::Text as u8 && applies(id) {
            sites.extend(
                mounts
                    .ancestors(&node)
                    .into_iter()
                    .filter_map(mode)
                    .map(AdmissionSite::Binding),
            );
        }
    }
    sites
}

/// Check AppKit presenters against the plan. A refused motion still needs native
/// hints during link inspection so the same binding gets only one diagnostic.
pub fn appkit_presenter_refusals(plan: &Plan, is_origin: bool) -> (Vec<PresenterRefusal>, bool) {
    let mut out = Vec::new();
    let mut report = |sites: BTreeSet<_>, key: &str, message: &str, repair: &str| {
        if sites.is_empty() {
            return false;
        }
        out.push(PresenterRefusal {
            key: key.into(),
            message: message.into(),
            repair: repair.into(),
            sites,
        });
        true
    };
    report(
        exact_core_plan::native_tables::listeners(plan, EventKind::Selectionchange)
            .filter_map(|(id, node)| {
                (node.node_type != NodeType::TextInput as u8
                    && !exact_core_plan::selectable_text::<{ u32::MAX }>(
                        plan,
                        id,
                        exact_core_plan::AdmissionHost::AppKit,
                    ))
                .then_some(AdmissionSite::Node(id))
            })
            .collect(),
        "handlers.event.selectionchange",
        "selectionchange needs a text field or a selectable paragraph on macOS",
        "Set user-select to text on a passive paragraph.",
    );
    for row in vertical_refusals(plan, "macOS") {
        report(row.sites, &row.key, &row.message, &row.repair);
    }
    let pasted = exact_core_plan::native_tables::listeners(plan, EventKind::Paste);
    let (message, guidance) = if is_origin {
        (
            "a macOS Origin app cannot hand pasted files to its server",
            "Use `input` or `change` to read the updated field value, including pasted text.",
        )
    } else {
        (
            "`paste=` needs a bound `list`, a `textarea` or a one-line text `input` on macOS",
            "Add `bind=` to the virtualized list or move `paste=` to the `textarea` or `input` that takes the keyboard. Password, search and `multiple` inputs keep AppKit's paste.",
        )
    };
    report(
        pasted
            .filter(|(_, node)| {
                is_origin
                    || (!exact_core_plan::hears_paste(plan, node)
                        && exact_core_plan::lists::selection(plan, node).is_none())
            })
            .map(|(id, _)| AdmissionSite::Node(id))
            .collect(),
        "handlers.event.paste",
        message,
        guidance,
    );
    if is_origin {
        report(
            exact_core_plan::file_inputs(plan)
                .map(AdmissionSite::Node)
                .collect(),
            "host.macos.unpresented-control.file",
            "a macOS Origin app cannot hand picked files to its server",
            "Remove the file input from the macOS view.",
        );
        report(
            crate::video_control_sites(plan).collect(),
            "host.macos.video-controls",
            "macOS Origin products do not yet present native video playback controls (`controls`)",
            "set `controls=false` or remove `controls` in a macOS Origin app",
        );
        let file_target = |b: BindingsRow| {
            b.is_prop(PropId::DropAccept)
                && b.direct_text(plan)
                    .is_some_and(exact_core_plan::file_drop_filter)
        };
        report(
            (0..)
                .zip(plan.bindings.iter())
                .filter(|(_, b)| file_target(*b))
                .map(|(id, _)| AdmissionSite::Binding(BindingsId(id)))
                .collect(),
            "host.macos.file-drops",
            "A macOS Origin app cannot receive files that a person drags from Finder.",
            "Remove the file drop target or receive files in an app without an Origin collection.",
        );
    }
    let mut wheels = BTreeSet::new();
    let mut menus = BTreeSet::new();
    let mut submits = BTreeSet::new();
    let mut zoom_pans = BTreeSet::new();
    for (index, node) in (0..).zip(plan.nodes.iter()) {
        // A mouse drag scrolls nothing, so the value counts only for a `pan` and on a surface.
        let canvas = node.node_type == NodeType::Canvas as u8;
        let pans = (node.handlers.iter()).any(|id| plan.handler(id).event == EventKind::Pan);
        zoom_pans.extend(node.bindings.iter().filter_map(|id| {
            let binding = plan.binding(id);
            let action = binding
                .direct_text(plan)
                .filter(|_| binding.is_style(StyleId::TouchAction) && (canvas || pans))?;
            (action.ends_with(" pinch-zoom") && (canvas || action != "pan-x pan-y pinch-zoom"))
                .then_some(AdmissionSite::Binding(id))
        }));
        for id in node.handlers.iter() {
            let handler = plan.handler(id);
            let site = AdmissionSite::Handler(exact_plan::NodesId(index), id);
            if handler.event == EventKind::Wheel
                && exact_core_plan::wheel_consumption(plan, handler.action).is_none()
            {
                wheels.insert(site);
            } else if is_origin
                && handler.event == EventKind::Contextmenu
                && exact_core_plan::selectable_text::<{ u32::MAX }>(
                    plan,
                    exact_plan::NodesId(index),
                    exact_core_plan::AdmissionHost::AppKit,
                )
                && exact_core_plan::paragraph_menu_veto(plan, &node).is_none()
            {
                menus.insert(site);
            } else if is_origin
                && handler.event == EventKind::Submit
                && node.node_type == NodeType::TextInput as u8
            {
                submits.insert(site);
            }
        }
    }
    report(
        zoom_pans,
        "host.macos.touch-action",
        "macOS cannot combine these pan directions with `pinch-zoom` on this element.",
        "Keep the pan directions and omit `pinch-zoom` from `touch-action`.",
    );
    report(
        submits,
        "host.macos.field-submit",
        "A macOS Origin app cannot run a field's `submit` handler.",
        "Move the action to a button with `press=`.",
    );
    report(
        menus,
        "handlers.contextmenu-conditional",
        "AppKit must decide whether to show the text menu before `contextmenu` runs.",
        "Move `preventDefault()` before any branch or omit it.",
    );
    report(
        wheels,
        "handlers.event.wheel",
        "AppKit must decide whether to scroll before the wheel handler runs",
        "move preventDefault() before any branch or leave the wheel passive",
    );
    report(
        crate::progressive_blur_bindings(plan)
            .map(AdmissionSite::Binding)
            .collect(),
        "host.macos.progressive-blur",
        "AppKit's materials are uniform and cannot fade like `progressive-blur`",
        "On macOS, choose a uniform material such as `thin`, or `none`.",
    );
    report(
        (0..)
            .zip(plan.bindings.iter())
            .filter(|(_, b)| {
                let mut mirrors = false;
                b.is_style(StyleId::Scale)
                    && {
                        closed_factors(plan, b, |[x, y]| mirrors |= x * y < 0.0);
                        mirrors
                    }
            })
            .map(|(id, _)| AdmissionSite::Binding(BindingsId(id)))
            .collect(),
        "host.macos.mirrored-scale",
        "AppKit cannot mirror a view with a `scale` whose two factors have opposite signs",
        "On macOS, draw the mirrored picture as its own asset or symbol, or use factors of the same sign.",
    );
    let animations = report(
        crate::animation_bindings(plan)
            .filter(|id| !all_stops(plan, &plan.binding(*id), |_| true))
            .map(AdmissionSite::Binding)
            .collect(),
        "host.macos.keyframe-animations",
        "macOS native host supports only background-color, opacity, scale, translate and planar rotate tracks in CSS keyframe animations (`Table::KeyframeAnim`)",
        "use background-color, opacity, scale, translate or rotate keyframes with fixed timing choices",
    );
    if !is_origin {
        out.extend(crate::native::length_refusals(
            plan,
            crate::APPKIT_LITERAL_COLOURS,
        ));
    }
    (out, animations)
}
