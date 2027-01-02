use super::*;

/// Whether an element offers the presses of other buttons to assistive technology.
pub fn access_actions(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityActions)
}

/// Whether an element keeps the focus while it names another as the active one.
pub fn active_descendants(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityActiveDescendant)
}

/// Whether an app has a table, builds its own list box, tree or grid, or describes the place of an
/// element in one. A role that the plan does not close can be one of them.
pub fn access_sets(plan: &Plan) -> bool {
    use crate::vocab::PropId;
    plan.bindings.unique_iter().any(|b| {
        let Some(prop) = PropId::from_wire(b.id).filter(|_| b.kind == BindingKind::Prop) else {
            return false;
        };
        let mut set = prop.widget_aria().is_some();
        if prop == PropId::AccessibilityRole {
            let closed = closed_words(plan, &b, |words| {
                set |= words
                    .split_ascii_whitespace()
                    .any(|word| matches!(word, "listbox" | "table" | "tree" | "grid" | "treegrid"));
            });
            set |= !closed;
        }
        // The plan inspection refuses a table whose tag is not fixed.
        if prop == PropId::SemanticTag {
            closed_words(plan, &b, |word| set |= word == "table");
        }
        set
    })
}

/// Whether an element is on or off: a checkbox, a switch, or an element that has or can get a role of one.
pub fn two_states(plan: &Plan) -> bool {
    needs_toggle(plan)
        || plan.bindings.unique_iter().any(|b| {
            let mut found = false;
            b.is_prop(crate::vocab::PropId::AccessibilityRole)
                && (!closed_words(plan, &b, |words| {
                    found |= words.split_ascii_whitespace().any(|word| {
                        matches!(
                            word.to_ascii_lowercase().as_str(),
                            "checkbox" | "switch" | "radio" | "menuitemcheckbox" | "menuitemradio"
                        )
                    });
                }) || found)
        })
}

/// Whether an element can be a group whose keys a desktop host supplies.
pub fn key_groups(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| {
        let mut found = false;
        b.is_prop(crate::vocab::PropId::AccessibilityRole)
            && (!closed_words(plan, &b, |words| {
                found |= words.split_ascii_whitespace().any(|word| {
                    ["toolbar", "grid", "radiogroup", "listbox", "tree"]
                        .iter()
                        .any(|role| word.eq_ignore_ascii_case(role))
                });
            }) || found)
    })
}

/// Whether a button or link opens a hint.
pub fn interest_hints(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::Interestfor)
}

/// Whether an element has a description that assistive technology reads after its name.
pub fn descriptions(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityHint)
}

/// Whether an element offers a description list to assistive technology.
pub fn access_details(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityDetails)
}

/// Whether a text says how a screen reader reads it.
pub fn speak_as(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilitySpeakAs)
}

/// Whether a button chooses how to handle the click that activates its window.
pub fn accepts_first_click(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AcceptsFirstClick)
}

/// Whether a box moves the window by its empty space.
pub fn app_region(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AppRegion)
}

/// Whether an element can fly in from another place (LLP 1013.000).
pub fn shared_elements(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::SharedElement)
}

/// Whether a `:hover` block writes something that a native host draws.
pub fn hover_looks(plan: &Plan) -> bool {
    draws_look(plan, 1)
}

/// Whether a `:focus-visible` block writes something that a native host draws.
pub fn focus_looks(plan: &Plan) -> bool {
    draws_look(plan, 2)
}

/// The focus properties UIKit paints on the control itself.
pub fn uikit_focus_looks(plan: &Plan) -> bool {
    use crate::vocab::StyleId as S;
    plan.looks.iter().any(|look| {
        look.held() == 2
            && look.up() == 0
            && look.bindings.iter().any(|id| {
                matches!(
                    plan.binding(id).style_id(),
                    Some(S::BackgroundColor | S::Opacity | S::Scale | S::OutlineStyle)
                )
            })
    })
}

/// Whether a block of the state `held` writes something that a native host draws. It draws no
/// `box-shadow` and no `outline`.
pub(super) fn draws_look(plan: &Plan, held: u8) -> bool {
    use crate::vocab::StyleId as S;
    let looks = plan.looks.iter().filter(|look| look.held() == held);
    let rows = looks.flat_map(|look| look.bindings.iter());
    rows.filter_map(|id| plan.binding(id).style_id()).any(|id| {
        matches!(
            id,
            S::BackgroundColor
                | S::TextColor
                | S::Opacity
                | S::Scale
                | S::BorderColorTop
                | S::BorderColorRight
                | S::BorderColorBottom
                | S::BorderColorLeft
        )
    })
}

/// Whether a catalog or a lang attribute sets the language of the text.
pub fn text_language(plan: &Plan) -> bool {
    plan.locale.is_some() || declares_text_language(plan)
}

/// Only an authored lang attribute requires a host that can typeset each run in its language.
pub fn declares_text_language(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::Lang)
}

/// Whether an element has a setting that a screen reader takes beside its name and description.
pub fn access_options(plan: &Plan) -> bool {
    input_labels(plan)
        || drop_points(plan)
        || drag_points(plan)
        || activation_point(plan)
        || button_value(plan)
}

/// Whether a button names the glass that it shares with its neighbours.
pub fn glass_unions(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::GlassUnion)
}

/// Whether a keyed list offers a named subset to VoiceOver.
pub fn list_rotors(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::ListRotor)
}

/// A mounted row inherits its parent's membership test, even if the row is itself a list.
pub fn window_rotor(binding: &exact_plan::BindingsRow) -> bool {
    binding.written && binding.is_prop(crate::vocab::PropId::ListRotor)
}

pub fn window_rotors(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| window_rotor(&b))
}

/// Whether a button has other names for Voice Control.
pub fn input_labels(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityInputLabels)
}

/// Whether a button has a value for a screen reader to read after its name.
pub fn button_value(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityValue)
}

/// Whether an element names drag sources for VoiceOver.
pub fn drag_points(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityDragPoints)
}

/// Whether an element names drag destinations for VoiceOver.
pub fn drop_points(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityDropPoints)
}

/// Whether an element says where VoiceOver's touch starts.
pub fn activation_point(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AccessibilityActivationPoint)
}

/// On a scroll port the inset sets margins. On a bottom bar it names the
/// port, even when the chosen ID depends on a component argument.
pub fn has_bottom_bar(plan: &Plan) -> bool {
    use crate::vocab::{NodeType, PropId};
    plan.nodes.iter().any(|node| {
        node.node_type != NodeType::ScrollView as u8
            && node.node_type != NodeType::List as u8
            && node_bindings(plan, &node).any(|b| b.is_prop(PropId::ScrollContentInset))
    })
}

/// Whether a bottom bar can name a native view, even one with a computed ID.
pub fn bar_reaches_native_view(plan: &Plan) -> bool {
    native_bar_target(plan, true).is_some()
}

/// Refuse a native target only when the plan establishes its ID.
pub fn bar_over_native_view(plan: &Plan) -> Option<(exact_plan::NodesId, String)> {
    native_bar_target(plan, false)
}

fn native_bar_target(plan: &Plan, include_computed: bool) -> Option<(exact_plan::NodesId, String)> {
    use crate::vocab::{NodeType, PropId};
    use exact_plan::NodesRow;
    if !has_bottom_bar(plan) {
        return None;
    }
    let visit =
        |node: &NodesRow| node_bindings(plan, node).any(|b| b.is_prop(PropId::NavigationKey));
    let mut views = Vec::new();
    for node in plan.nodes.iter() {
        if node.node_type != NodeType::NativeView as u8 || visit(&node) {
            continue;
        }
        for b in node_bindings(plan, &node).filter(|b| b.is_prop(PropId::Id)) {
            if closed_words(plan, &b, |id| views.push((node, Some(String::from(id))))) {
                continue;
            }
            // A condition can call a helper even when both IDs are literal.
            for result in crate::code::results::<false>(plan, b.expr, |_| false) {
                let id = result.and_then(|v| v.as_str().map(String::from));
                if id.is_some() || include_computed {
                    views.push((node, id));
                }
            }
        }
    }
    if views.is_empty() {
        return None;
    }
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    let mut found = None;
    mounts.visit_child_sites(|bar, parent, _| {
        let node = plan.node(bar);
        if found.is_some() || visit(&node) {
            return;
        }
        let under = |view: &NodesRow| {
            mounts
                .ancestors_until(view.parent, view.arm, None, |id, _, _| {
                    id == parent || visit(&plan.node(id))
                })
                .contains(&parent)
        };
        for b in node_bindings(plan, &node).filter(|b| b.is_prop(PropId::ScrollContentInset)) {
            // Contract requires a complete literal declaration in each arm.
            for value in written_results(plan, b.expr) {
                let Some((target, _)) =
                    value.as_str().and_then(exact_schema::safe_area::bottom_bar)
                else {
                    continue;
                };
                if views
                    .iter()
                    .any(|(view, id)| id.as_deref().is_none_or(|id| id == target) && under(view))
                {
                    found = Some((bar, String::from(target)));
                    return;
                }
            }
        }
    });
    found
}

pub fn scroller_style(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::ScrollerStyle)
}

/// Whether a `scroll` draws its content past the edges beside its axis.
pub fn scroll_clip_margin(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::ScrollClipMargin)
}

/// Whether a page asks its sheet to reach the top of the screen.
pub fn full_size_content(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::NavigationFullSizeContent)
}

/// Whether a `scroll` lets a person zoom its child.
pub fn max_zoom(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::MaxZoom)
}

/// Whether a scroll saves or restores the position of its zoomed child.
pub fn zoom_state(plan: &Plan) -> bool {
    use crate::vocab::PropId::*;
    plan.handlers
        .iter()
        .any(|h| h.event == exact_plan::EventKind::Zoomend)
        || [InitialZoom, ZoomCenterX, ZoomCenterY]
            .into_iter()
            .any(|p| binds_property(plan, p))
}
