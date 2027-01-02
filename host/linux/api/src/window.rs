use super::{iframe, motion, presenter, BindingKind, NodeType, Plan, PropId};
use exact_core_plan::native_tables::NativeTables;

pub fn reads_page(plan: &Plan) -> bool {
    plan.sources.iter().any(|s| plan.str(s.name) == "exactPage")
}

pub fn before_unload(plan: &Plan) -> bool {
    exact_core_plan::native_tables::root_before_unload(plan) != Ok(false)
}

/// Whether an element hears a key. Only then does the window listen for keys.
pub fn keydown(plan: &Plan) -> bool {
    use exact_plan::EventKind::Key;
    key_routes(plan) || plan.handlers.iter().any(|h| h.event == Key)
}

/// Whether an element hears the release of a key, or a key on its way in.
pub(super) fn key_routes(plan: &Plan) -> bool {
    use exact_plan::EventKind::{Keycapture, Keyup};
    let mut handlers = plan.handlers.iter();
    handlers.any(|h| matches!(h.event, Keycapture | Keyup))
}

/// Whether a command only changes the colours of its window, so that a window without other
/// commands can take it.
#[cfg(any(feature = "activities", feature = "signed-live"))]
pub(crate) fn recolours(name: &str, arguments: u64) -> bool {
    matches!((name, arguments), ("setScheme", 1) | ("setMode", 2))
}

/// Whether an action opens a web address in an app without an `iframe`. The presenter with the
/// window's commands and `web-links` runs it. A build without that feature refuses `openURL` by its
/// links alone.
pub fn opens_browser(plan: &Plan) -> bool {
    cfg!(feature = "web-links")
        && !iframe(plan)
        && exact_core_plan::any_command(plan, |name, _| name == "openURL")
}

#[derive(Default, PartialEq)]
pub(super) struct Interactions {
    pub(super) motion: bool,
    /// A gesture, a row that a drag reorders or a sheet that a drag sizes.
    pub(super) drags: bool,
    pub(super) collection_commands: bool,
    pub(super) other_commands: bool,
}

pub(super) fn command_control(name: &str) -> bool {
    matches!(
        name,
        "select" | "checkbox" | "switch" | "range" | "date" | "time"
    ) || (cfg!(feature = "commands") && name == "file")
}

/// Whether the window plays a transition, an animation, a transform or a gesture.
pub fn moves(plan: &Plan) -> bool {
    interactions(plan, false).motion
}

pub(super) fn interactions(plan: &Plan, drawing: bool) -> Interactions {
    let mut used = beside_decorations(plan, drawing);
    used.collection_commands |= exact_core_plan::field_decorations(plan);
    used
}

/// What an app uses apart from `decorations`, for a window that draws those without the commands.
pub(super) fn beside_decorations(plan: &Plan, drawing: bool) -> Interactions {
    use exact_core_plan::{native_tables::binding_uses_menu_placement, BindingKey};
    use PropId::*;
    let mut drags = false;
    let mut collection_commands = presenter::editor_commands(plan)
        || presenter::shows_picker(plan)
        || presenter::takes_pointers(plan)
        || presenter::text_selection(plan);
    let mut placed = false;
    let other_commands = presenter::opens_windows(plan) || reads_page(plan);
    for b in plan.bindings.iter().filter(|b| b.kind == BindingKind::Prop) {
        match PropId::from_wire(b.id) {
            Some(Dataset) => drags |= exact_core_link::literal_gesture(plan, &b).is_some(),
            Some(ReorderFor | ReorderGroup | HeightDragFor) => drags = true,
            Some(AccessibilityKeyShortcuts) => collection_commands |= !drawing,
            Some(MenuPlacement | MenuRemove | Title) if cfg!(feature = "tray") => placed = true,
            Some(MenuPlacement | MenuRemove | MenuKeys | Title) => collection_commands = true,
            Some(SemanticTag) => collection_commands |= b.direct_text(plan) == Some("label"),
            Some(Type) => {
                collection_commands |= b
                    .direct_text(plan)
                    .is_some_and(|name| name == "color" || command_control(name))
            }
            _ => {}
        }
    }
    // The panel shows a status item with its `title` and Quit. None of them needs a menu bar.
    collection_commands |= cfg!(feature = "tray")
        && placed
        && plan.nodes.iter().any(|n| {
            let bindings = || n.bindings.iter().map(|id| plan.binding(id));
            let item = bindings().any(|b| binding_uses_menu_placement(plan, &b, "status"));
            let quit = |s: &str| s.split_whitespace().eq(["status-quit"]);
            bindings().any(|b| {
                !item && (b.is_prop(MenuPlacement) || b.is_prop(Title))
                    || b.is_prop(MenuRemove) && !b.direct_text(plan).is_some_and(quit)
            })
        });
    collection_commands |= plan.nodes.iter().any(|n| {
        NodeType::from_wire(n.node_type) == Some(NodeType::TextInput)
            && n.bindings
                .iter()
                .map(|id| plan.binding(id))
                .any(|b| b.kind == BindingKind::Prop && b.id == PropId::Markup as u16)
    });
    Interactions {
        motion: drags || motion::used(plan),
        drags,
        collection_commands,
        other_commands,
    }
}

/// The tables of a window. `DRAWN` adds what only the uniform renderer draws.
const fn tables<const DRAWN: bool>() -> NativeTables {
    let window = NativeTables::GTK
        .with_full_screen()
        .with_intersections()
        .with_before_unload()
        .with_uniform_renderer(DRAWN);
    #[cfg(feature = "reader")]
    let window = window.with_frame_moves();
    #[cfg(feature = "videos")]
    let window = window.with_gtk_video();
    #[cfg(feature = "popover-commands")]
    let window = window.with_popover_commands();
    #[cfg(feature = "sounds")]
    let window = window.with_sounds();
    window
}

pub fn desktop_links() -> exact_core_plan::Links {
    exact_core_plan::Links {
        native: Some(const { &tables::<{ cfg!(feature = "uniform") }>() }),
        styles: Some(&motion::STYLES),
        columns: Some(exact_core_link::VISIBILITY_COLUMNS),
        ..exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Neutral, true)
    }
}

/// Whether a plan has a button beside the system's clock.
pub fn status_item(plan: &Plan) -> bool {
    exact_core_plan::native_tables::plan_uses_menu_placement(plan, "status")
}

/// The commands and controls of the window. `opens` admits `openURL`.
fn native<const DRAWN: bool>(plan: &Plan, opens: bool) -> &'static NativeTables {
    #[cfg(feature = "tray")]
    if status_item(plan) {
        #[cfg(feature = "web-links")]
        if opens {
            return const { &tables::<DRAWN>().with_kept_window().with_web_links() };
        }
        return const { &tables::<DRAWN>().with_kept_window() };
    }
    #[cfg(feature = "web-links")]
    if opens {
        return const { &tables::<DRAWN>().with_web_links() };
    }
    let _ = (plan, opens);
    const { &tables::<DRAWN>() }
}

/// A status item takes no room in the window, and can bring back a window that the app hides.
/// The presenter of an `iframe` and the one with the window's commands run `openURL`.
pub fn window_links(plan: &Plan) -> exact_core_plan::Links {
    let links = exact_core_plan::Links {
        native: Some(native::<{ cfg!(feature = "uniform") }>(plan, true)),
        ..desktop_links()
    };
    #[cfg(feature = "tray")]
    if status_item(plan) {
        return exact_core_plan::Links {
            columns: Some(const { &exact_core_link::VISIBILITY_COLUMNS.with_status_items() }),
            ..links
        };
    }
    links
}

/// `links` for a window that runs `openURL` only beside an `iframe` or if it `opens` pages. `drawn` says
/// whether the uniform renderer draws the window.
pub fn opened(
    plan: &Plan,
    links: exact_core_plan::Links,
    opens: bool,
    drawn: bool,
) -> exact_core_plan::Links {
    let opens = opens || iframe(plan);
    let native = match drawn {
        true => native::<true>(plan, opens),
        false => native::<false>(plan, opens),
    };
    exact_core_plan::Links {
        native: Some(native),
        ..links
    }
}
