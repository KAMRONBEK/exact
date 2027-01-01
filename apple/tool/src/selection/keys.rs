use super::{has_prop, listens, literal_string, names_role};
use exact_apple_stamp::kinds::native_kind;
use exact_core_plan::{handles, native_tables::listeners, node_bindings, BindingKey};
use exact_plan::{EventKind, NodesRow, Plan};
use exact_scene_images::Kind;
use exact_schema::{NodeType, PropId};

/// Whether UIKit mounts the node as a control because of what the app gave it.
pub(super) fn custom_control(plan: &Plan, node: &NodesRow, kind: Option<Kind>) -> bool {
    kind == Some(Kind::Pressable)
        || has_prop(plan, node, PropId::Href)
        || matches!(kind, Some(Kind::Box | Kind::Text)) && handles(plan, node, EventKind::Press)
}

pub(crate) fn custom_controls(plan: &Plan) -> bool {
    plan.nodes
        .iter()
        .any(|node| custom_control(plan, &node, native_kind(plan, &node)))
}

fn keyboard_control(plan: &Plan, node: &NodesRow) -> bool {
    let kind = native_kind(plan, node);
    matches!(kind, Some(Kind::Button | Kind::Checkbox | Kind::Switch))
        || custom_control(plan, node, kind)
}

pub(crate) fn keyboard_controls(plan: &Plan, named: bool) -> bool {
    plan.nodes
        .iter()
        .any(|node| (!named || has_prop(plan, &node, PropId::Id)) && keyboard_control(plan, &node))
}

/// A listener on a field beside a button cannot hear the button. Follow
/// component calls and slot fills just as the admission check does.
pub(crate) fn control_events(plan: &Plan) -> bool {
    use EventKind::{Blur, Focus, Focusin, Focusout};
    if !plan
        .handlers
        .iter()
        .any(|h| matches!(h.event, Focus | Blur | Focusin | Focusout))
    {
        return false;
    }
    let mut cache = Default::default();
    let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(plan, &mut cache);
    let bubbles = |node: &NodesRow| handles(plan, node, Focusin) || handles(plan, node, Focusout);
    plan.nodes.iter().any(|node| {
        keyboard_control(plan, &node)
            && (handles(plan, &node, Focus)
                || handles(plan, &node, Blur)
                || bubbles(&node)
                || mounts
                    .ancestors(&node)
                    .iter()
                    .any(|&id| bubbles(&plan.node(id))))
    })
}

/// An ordinary separator uses the accessibility presenter. Its adjustment
/// needs the key route too when the handler can stop propagation.
pub(crate) fn window_keys(plan: &Plan) -> bool {
    [EventKind::Keycapture, EventKind::Keyup]
        .into_iter()
        .any(|event| listens(plan, event))
        || listeners(plan, EventKind::Key).any(|(_, node)| {
            !node_bindings(plan, &node).any(|b| {
                b.is_prop(PropId::AccessibilityRole)
                    && literal_string(plan, b.expr) == Some("separator")
            })
        })
        || (listens(plan, EventKind::Key)
            && exact_core_plan::any_command(plan, |name, _| name == "stopPropagation"))
}

// Keyboard-backed separators have no text editor. Select a key receiver without
// bringing in the editing window or field handlers for a standalone divider.
// VoiceOver adjusts an app's own spinbutton through the same receiver.
pub(crate) fn separator_keys(plan: &Plan) -> bool {
    listeners(plan, EventKind::Key).any(|(_, node)| {
        node_bindings(plan, &node).any(|b| {
            b.is_prop(PropId::AccessibilityRole)
                && names_role(plan, b.expr, &["separator", "spinbutton"])
        })
    })
}

/// What a box or canvas can hear once it has the focus.
const KEYS: &[EventKind] = &[EventKind::Key, EventKind::Keyup];

// A lone separator adjusts through accessibility, without the window's key route.
fn key_surfaces(plan: &Plan, kind: NodeType) -> impl Iterator<Item = NodesRow> + '_ {
    exact_core_plan::key_surfaces(plan, KEYS)
        .filter(move |node| node.node_type == kind as u8 && window_keys(plan))
}

/// A box with `tabindex` and `keydown` or `keyup` takes the focus.
pub(crate) fn key_box(plan: &Plan) -> bool {
    key_surfaces(plan, NodeType::View).next().is_some()
}

/// A canvas with `tabindex` and `keydown` or `keyup` takes the focus and hears both keyboards.
pub(crate) fn key_canvas(plan: &Plan) -> bool {
    key_surfaces(plan, NodeType::Canvas).next().is_some()
}

/// The software keyboard of a canvas makes the page shorter, as a field's does.
pub(crate) fn canvas_keyboard(plan: &Plan) -> bool {
    window_keys(plan) && exact_core_plan::canvas_keyboard(plan, KEYS)
}

/// The class whose boxes VoiceOver can adjust. One that takes the focus also hears its keys.
pub(crate) fn separator_base(key_surface: bool) -> &'static str {
    if key_surface {
        "typealias SeparatorBase = KeyBox\n"
    } else {
        "typealias SeparatorBase = PlatformBox\n"
    }
}

#[test]
fn separator_keys_follow_the_authored_handler_without_selecting_fields() {
    use super::{accessibility, field_handles};
    let plan = |body| {
        contract::compile(&format!(
            "component App:\n  state last = \"\"\n  action move(k: string):\n    last = k\n  view:\n    column:\n      {body}\n"
        )).unwrap()
    };
    let passive = plan(r#"view role="separator" aria-label="Resize""#);
    assert!(accessibility(&passive));
    assert!(!separator_keys(&passive));
    let active = plan(r#"view role="separator" tabindex=0 keydown=move"#);
    assert!(separator_keys(&active));
    assert!(!window_keys(&active));
    assert!(!field_handles(&active, exact_plan::EventKind::Key));
    assert!(separator_keys(&plan("view role=last keydown=move")));
    assert!(!separator_keys(&plan(
        "view role=\"separator\"\n      input aria-label=\"Edit\" keydown=move"
    )));
    assert!(window_keys(&plan(r#"view role="region" keyup=move"#)));
    // A hardware keyboard also moves a spinbutton that has the focus.
    let spinbutton = plan(r#"view role="spinbutton" aria-label="Boxes" tabindex=0 keydown=move"#);
    assert!(accessibility(&spinbutton));
    assert!(separator_keys(&spinbutton) && window_keys(&spinbutton));
    let region = plan(r#"view role="region" keydown=move"#);
    assert!(!separator_keys(&region));
    assert!(window_keys(&region));
}

#[test]
fn a_box_or_canvas_needs_a_tab_stop_and_a_key_handler() {
    let plan = |body: &str| {
        contract::compile(&format!(
            "component App:\n  state last = \"\"\n  action hear(k: string):\n    last = k\n  view:\n    column:\n      {body}\n"
        ))
        .unwrap()
    };
    // The key box, the key canvas, and the canvas that resizes the page.
    for (body, chosen) in [
        ("view tabindex=0 keydown=hear", (true, false, false)),
        ("view tabindex=0 keyup=hear", (true, false, false)),
        ("view keydown=hear", (false, false, false)),
        (
            "view role=\"separator\" tabindex=0 keydown=hear",
            (false, false, false),
        ),
        ("view tabindex=0", (false, false, false)),
        (
            "input aria-label=\"A\" tabindex=0 keydown=hear",
            (false, false, false),
        ),
        ("canvas tabindex=0 keydown=hear", (false, true, false)),
        ("canvas tabindex=0 keyup=hear", (false, true, false)),
        (
            "canvas tabindex=0 inputmode=\"text\" keyup=hear",
            (false, true, true),
        ),
        (
            "canvas tabindex=0 inputmode=\"text\"",
            (false, false, false),
        ),
        (
            "canvas tabindex=0 inputmode=\"text\" keydown=hear",
            (false, true, true),
        ),
        (
            "canvas tabindex=0 inputmode=(last == \"\" ? \"text\" : \"none\") keydown=hear",
            (false, true, true),
        ),
        (
            "input aria-label=\"A\" inputmode=\"text\"\n      canvas tabindex=0 keydown=hear",
            (false, true, false),
        ),
    ] {
        let plan = plan(body);
        assert_eq!(
            (key_box(&plan), key_canvas(&plan), canvas_keyboard(&plan)),
            chosen,
            "{body}"
        );
    }
}
