//! Plan-level capability predicates shared across build tools and `exact-core-link` (`P9`).

use crate::paint::{field, PaintField};
use crate::style::paint_values::{
    active_text, has_scroll_container, has_style_value, literal_none, TRANSLATIONS,
};
use exact_core_plan::{any_word, binding_literal_value, enclosing_row, node_bindings, BindingKey};
use exact_kernel_style::{
    generated::{NodeType, PropId},
    StyleId,
};
use exact_plan::{BindingsRow, NodesId, NodesRow, Opcode, Plan, Value};

/// The vector catalogue owns the transforms of SVG shapes.
pub(crate) fn box_lists(p: &Plan) -> impl Iterator<Item = usize> + '_ {
    p.nodes
        .iter()
        .filter(|n| NodeType::from_wire(n.node_type).is_some_and(|ty| ty.svg_tag().is_none()))
        .flat_map(|n| n.bindings.iter())
        .filter(|id| p.binding(*id).is_style(StyleId::Transform))
        .map(|id| id.0 as usize)
}

pub(crate) fn animates_list(p: &Plan) -> bool {
    p.keyframes.iter().any(|rule| {
        let css = p.str(rule.css);
        css.contains("transform")
            && exact_motion::Keyframes::parse(css)
                .is_ok_and(|frames| frames.transforms().next().is_some())
    })
}

pub fn has_tilt(plan: &Plan, binding: &BindingsRow) -> bool {
    exact_core_plan::result_has(plan, binding.expr, |s| {
        exact_kernel_style::style::space::Transform::tilt(s).is_some()
    })
}

pub fn plan_uses_box_tilts(plan: &Plan) -> bool {
    box_lists(plan).any(|i| has_tilt(plan, &plan.binding(exact_plan::BindingsId(i as u32))))
}

pub fn plan_uses_box_lists(p: &Plan) -> bool {
    box_lists(p).next().is_some() || animates_list(p)
}

/// Whether `p` declares any `Image` node (`LLP 1224.000` D2).
pub fn plan_uses_images(p: &Plan) -> bool {
    p.nodes.iter().any(|n| n.node_type == NodeType::Image as u8)
}

/// Only image listeners select the canvas result queue. Native views have their own load events.
pub fn plan_uses_image_events(p: &Plan) -> bool {
    p.nodes.iter().any(|n| {
        n.node_type == NodeType::Image as u8
            && n.handlers.iter().any(|id| {
                matches!(
                    p.handler(id).event,
                    exact_plan::EventKind::Load | exact_plan::EventKind::Error
                )
            })
    })
}

/// Whether `p` declares >= 2 `tab` routes and may mount a native root `role="tablist"`
/// without `appearance="none"` whose `role="tab"` children carry symbols or bundled PNGs
/// (`LLP 1059` / `LLP 1212` native `UITabBarController` projection).
///
/// Conservative for dynamic roles/sources and repeated `for`-generated tab templates so a
/// build never omits `TabBarHost.swift` when the engine projects `Table::TabBar`.
pub fn plan_uses_native_tab_bar(p: &Plan) -> bool {
    any_native_tab_bar(p, |_| true)
}

/// Whether `p` can let a tab bar turn into a sidebar.
pub fn plan_uses_sidebar_tabs(p: &Plan) -> bool {
    uses_placement(p, "sidebar-adaptable") || exact_core_plan::customizable_tabs(p)
}

fn sidebar_column(p: &Plan, node: &NodesRow) -> bool {
    node_bindings(p, node)
        .any(|b| b.is_prop(PropId::ToolbarPlacement) && any_word(p, &b, |w| w == "sidebar"))
        && exact_core_plan::literal_text(p, node, PropId::SemanticTag) != Some("aside")
}

pub fn plan_uses_sidebar_sections(p: &Plan) -> bool {
    p.nodes.iter().any(|node| sidebar_column(p, &node))
}

/// Whether `p` declares an `aside` with `toolbarPlacement="sidebar"` (without `appearance="none"`)
/// that projects custom Contract views into a native window sidebar pane.
pub fn plan_uses_custom_sidebar(p: &Plan) -> bool {
    p.nodes.iter().any(|n| {
        let mut aside = false;
        let mut sidebar = false;
        let mut plain = false;
        for b in node_bindings(p, &n) {
            if b.is_prop(PropId::SemanticTag) && b.direct_text(p) == Some("aside") {
                aside = true;
            } else if b.is_prop(PropId::ToolbarPlacement) && any_word(p, &b, |w| w == "sidebar") {
                sidebar = true;
            } else if b.style_id() == Some(StyleId::Appearance) && b.direct_text(p) == Some("none")
            {
                plain = true;
            }
        }
        aside && sidebar && !plain
    })
}

pub fn plan_uses_sidebar_content(p: &Plan) -> bool {
    p.nodes.iter().any(|n| {
        node_bindings(p, &n).any(|b| {
            b.is_prop(PropId::SemanticTag) && matches!(b.direct_text(p), Some("header" | "footer"))
                || b.is_prop(PropId::ToolbarPlacement)
                    && any_word(p, &b, |w| w == "bottom")
                    && node_bindings(p, &n).any(|role| {
                        role.is_prop(PropId::AccessibilityRole)
                            && any_word(p, &role, |s| {
                                s.split_ascii_whitespace()
                                    .any(|w| w.eq_ignore_ascii_case("toolbar"))
                            })
                    })
        }) && enclosing_row(p, &n).is_some_and(|id| sidebar_column(p, &p.node(id)))
    })
}

fn has_role(p: &Plan, node: &NodesRow, roles: &[&str]) -> bool {
    node_bindings(p, node).any(|b| {
        b.is_prop(PropId::AccessibilityRole)
            && any_word(p, &b, |words| {
                words
                    .split_ascii_whitespace()
                    .any(|word| roles.iter().any(|role| role.eq_ignore_ascii_case(word)))
            })
    })
}

fn focus_group(p: &Plan, node: &NodesRow) -> bool {
    has_role(p, node, &["toolbar", "grid", "tablist", "listbox", "tree"])
}

/// A listbox or a tree also reads the labels and branches of its items.
pub fn plan_uses_choice_keys(p: &Plan) -> bool {
    exact_core_plan::has_focus_stops(p)
        && p.nodes
            .iter()
            .any(|n| has_role(p, &n, &["listbox", "tree"]))
}

/// A virtual list with keyboard choices can issue a reveal and a focus without an action.
pub fn window_choices(p: &Plan) -> bool {
    exact_core_plan::lists::uses_window(p)
        && p.nodes.iter().enumerate().any(|(i, n)| {
            exact_core_plan::lists::enabled(p, NodesId(i as u32))
                && has_role(p, &n, &["listbox", "tree"])
        })
        && exact_core_plan::has_focus_stops(p)
}

/// Only pages with a keyboard group need to remember a former row of controls.
pub fn plan_uses_focus_groups(p: &Plan) -> bool {
    exact_core_plan::has_focus_stops(p) && p.nodes.iter().any(|n| focus_group(p, &n))
}

/// A listener can be on a member, the group itself or a surrounding element.
pub fn android_key_routes(p: &Plan) -> bool {
    use exact_plan::EventKind::{Key, Keycapture, Keyup};
    if exact_core_plan::routes_keys(p) {
        return true;
    }
    let key = |event| matches!(event, Key | Keycapture | Keyup);
    if !p.handlers.iter().any(|h| key(h.event)) || !plan_uses_focus_groups(p) {
        return false;
    }
    let listens = |n: &NodesRow| n.handlers.iter().any(|id| key(p.handler(id).event));
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts: exact_core_plan::Mounts<'_> = exact_core_plan::Mounts::new(p, &mut index);
    p.nodes.iter().any(|n| {
        let group = focus_group(p, &n);
        let listener = listens(&n);
        group && listener
            || (group || listener)
                && mounts.ancestors(&n).into_iter().any(|id| {
                    let parent = p.node(id);
                    group && listens(&parent) || listener && focus_group(p, &parent)
                })
    })
}

fn uses_placement(p: &Plan, placement: &str) -> bool {
    p.nodes.iter().any(|n| {
        node_bindings(p, &n)
            .any(|b| b.is_prop(PropId::ToolbarPlacement) && any_word(p, &b, |w| w == placement))
    })
}

/// Check individual lists because a page can also have text-only tabs.
pub fn any_native_tab_bar(p: &Plan, include: impl Fn(NodesId) -> bool) -> bool {
    select_tab_bars(p, false, include).bar
}

/// What the native tab bar of a plan needs from the build.
#[derive(Default)]
pub struct NativeTabs {
    pub bar: bool,
    pub remote_icons: bool,
}

pub fn native_tabs(p: &Plan, photos: bool) -> NativeTabs {
    select_tab_bars(p, photos, |_| true)
}

/// Follows the engine's projection. A bound value counts for every word it can take.
pub fn select_tab_bars(p: &Plan, photos: bool, include: impl Fn(NodesId) -> bool) -> NativeTabs {
    let mut found = NativeTabs::default();
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts: exact_core_plan::Mounts<'_> = exact_core_plan::Mounts::new(p, &mut index);
    exact_core_plan::visit_native_tab_bars(&mounts, photos, include, |_, remote| {
        found.bar = true;
        found.remote_icons |= remote;
    });
    found
}

fn word_binding_active(p: &Plan, b: &BindingsRow, pred: fn(&str) -> bool) -> bool {
    !literal_none(p, b) && any_word(p, b, pred)
}

/// Whether `p` declares any active `backgroundMaterial`, `glassGroup`, `glassInteractive`,
/// or non-button `-exact-glass-tint` binding (`LLP 1053.000`).
pub fn plan_uses_material(p: &Plan) -> bool {
    let is_active_material = |name: &str| exact_kernel_style::generated::material(name).is_some();
    p.nodes.iter().any(|n| {
        let is_button = exact_core_plan::button(p, &n);
        node_bindings(p, &n).any(|b| {
            if b.is_style(StyleId::GlassTint) {
                return !is_button && word_binding_active(p, &b, active_text);
            }
            if b.is_prop(PropId::BackgroundMaterial) {
                return word_binding_active(p, &b, is_active_material);
            }
            let group = b.is_prop(PropId::GlassGroup);
            if !(group || b.is_prop(PropId::GlassInteractive)) || literal_none(p, &b) {
                return false;
            }
            match exact_core_plan::literal_value(p, &b) {
                Some(Value::Number(v)) => group && v.is_finite(),
                Some(Value::Bool(v)) => !group && v,
                Some(_) => false,
                None => true,
            }
        })
    })
}

/// The bindings that can set `backgroundMaterial="progressive-blur"`. A binding whose words cannot be
/// listed counts only in a plan that holds this one.
pub fn progressive_blur_bindings(p: &Plan) -> impl Iterator<Item = exact_plan::BindingsId> + '_ {
    let named = p.strings.iter().any(|s| s == "progressive-blur");
    (0..).zip(p.bindings.iter()).filter_map(move |(id, b)| {
        let blurs = named
            && b.is_prop(PropId::BackgroundMaterial)
            && word_binding_active(p, &b, |w| w == "progressive-blur");
        blurs.then_some(exact_plan::BindingsId(id))
    })
}

/// Only an app that names the material links the code that draws it (P9).
pub fn plan_uses_progressive_blur(p: &Plan) -> bool {
    progressive_blur_bindings(p).next().is_some()
}

/// Whether `p` declares any glass `buttonStyle` (`glass`, `prominent-glass`, `clear-glass`,
/// `prominent-clear-glass`), used by hosts that back glass buttons with a backdrop view.
pub fn plan_uses_glass_button(p: &Plan) -> bool {
    let is_glass_style = |name: &str| {
        matches!(
            name,
            "glass" | "prominent-glass" | "clear-glass" | "prominent-clear-glass"
        )
    };
    plan_uses_button_style(p, is_glass_style)
}

/// Whether a button of `p` can take `prominent-glass`, on which UIKit recolours a title.
pub fn plan_uses_prominent_glass(p: &Plan) -> bool {
    plan_uses_button_style(p, |name| name == "prominent-glass")
}

fn plan_uses_button_style(p: &Plan, matches: fn(&str) -> bool) -> bool {
    p.bindings
        .unique_iter()
        .any(|b| b.is_prop(PropId::ButtonStyle) && word_binding_active(p, &b, matches))
}

pub fn plan_uses_destructive_button(p: &Plan) -> bool {
    p.nodes.iter().any(|n| {
        exact_core_plan::button(p, &n)
            && node_bindings(p, &n).any(|b| b.is_prop(PropId::Destructive))
    })
}

/// Whether `p` declares any native `<button>` carrying non-default `Table::ButtonFace`
/// overrides (`LLP 1069.011.001`). Plain default buttons emit zero rows and stay off `exact_native`.
pub fn plan_uses_button_face(p: &Plan) -> bool {
    exact_core_plan::needs_button_face(p, |b| {
        word_binding_active(p, b, |name| {
            exact_kernel_style::generated::button_style(name).is_some()
        })
    })
}

/// Whether the app needs the device's time or place while it runs.
pub fn plan_uses_android_wall_clock(p: &Plan) -> bool {
    exact_origin_state::time::reads_wall_clock(p) || exact_core_plan::shows_time(p)
}

pub fn plan_uses_android_progress(p: &Plan) -> bool {
    p.nodes.iter().any(|n| {
        n.node_type == NodeType::Control as u8
            && node_bindings(p, &n)
                .any(|b| b.is_prop(PropId::Type) && b.direct_text(p) == Some("progress"))
    })
}

/// Whether a canvas passes its surface a colour that is a role in some mode, not a fixed one.
fn passes_colour_role(p: &Plan) -> bool {
    use exact_core_plan::{surface_colour, surface_colours, surface_role};
    let args = p.surfaces.iter().flat_map(|surface| surface.args.iter());
    let mut texts = args.filter_map(|arg| surface_colour(p, arg));
    p.has_surface_colors()
        && texts.any(|text| {
            surface_colours(p, text)
                .any(|colour| surface_role(&colour.own.unwrap_or(colour.value)).is_some())
        })
}

/// Native control defaults read the same palette as authored colour roles.
pub fn plan_uses_android_palette(p: &Plan) -> bool {
    plan_uses_colour_roles(p)
        || passes_colour_role(p)
        || plan_uses_android_progress(p)
        || exact_core_plan::needs_toggle(p)
        || exact_core_plan::needs_slider(p)
        || plan_uses_refresh(p)
        || p.bindings.unique_iter().any(|b| {
            b.is_style(StyleId::CaretColor) && crate::open_colours::caret_follows_host(p, &b)
                || b.is_prop(PropId::ButtonStyle)
                    && word_binding_active(p, &b, |name| {
                        exact_kernel_style::generated::button_style(name)
                            .is_some_and(|style| matches!(style.look, "fill" | "soft" | "ua"))
                    })
        })
}

/// A clip and its corners must belong to the same node. A bound overflow can change at runtime.
pub fn plan_uses_android_rounded_clips(plan: &Plan) -> bool {
    use crate::paint::PaintValue::{Em, Percent, Points, Rem};
    use crate::Declaration::{Clear, Paint};

    let zero = |b: &BindingsRow, v: &Value| match crate::style::parse(plan, b, v) {
        Some(Clear) => true,
        Some(Paint(op)) => {
            matches!(op.value, Points(n) | Percent(n) | Em(n) | Rem(n) if f32::from_bits(n) == 0.)
        }
        _ => false,
    };
    let mut button_face = None;
    plan.nodes.iter().any(|node| {
        let clips = (exact_core_plan::CLIPS.axes)(plan, &node) != [false; 2]
            || node_bindings(plan, &node).any(|b| {
                (b.is_style(StyleId::OverflowX) || b.is_style(StyleId::OverflowY))
                    && b.direct_text(plan).is_none()
            });
        if !clips {
            return false;
        }
        let button = exact_core_plan::button(plan, &node);
        // A button face and the checked radio state can supply corners at presentation time.
        button && *button_face.get_or_insert_with(|| plan_uses_button_face(plan))
            || node_bindings(plan, &node).any(|b| {
                if button && b.is_prop(PropId::AccessibilityRole) {
                    return b.direct_text(plan).is_none_or(|role| role == "radio");
                }
                let paint = b.style_id().and_then(|id| field(id.name()));
                matches!(paint, Some(PaintField::Corner(_)))
                    && !all_closed::<0>(plan, &b, true, &zero)
            })
    })
}

pub fn plan_uses_page_scroll(plan: &Plan) -> bool {
    exact_core_plan::any_command(plan, |name, n| name == "scrollBy" && n == 2)
}

/// A list seek also needs the native scroll view to reveal the mounted row.
pub fn plan_uses_element_scroll(p: &Plan) -> bool {
    exact_core_plan::any_command(p, |name, n| {
        matches!((name, n), ("scrollIntoView", 4 | 7) | ("scrollBy", 2 | 3))
    }) || window_choices(p)
}

/// A swipe can expose children outside an unclipped row even without a reveal command.
pub fn plan_uses_android_overflow(p: &Plan) -> bool {
    has_scroll_container(p) || plan_uses_element_scroll(p)
}

fn field_command(name: &str, n: u64) -> bool {
    matches!(
        name,
        "focus" | "blur" | "selectText" | "setRangeText" | "format"
    ) || (name == "setSelectionRange" && matches!(n, 3..=5))
}

pub fn plan_uses_set_range_text(p: &Plan) -> bool {
    exact_core_plan::any_command(p, |name, _| name == "setRangeText")
}

/// UIKit can install field commands independently of app appearance.
pub fn plan_uses_field_commands(p: &Plan) -> bool {
    p.uses_text_ranges() || exact_core_plan::any_command(p, field_command) || window_choices(p)
}

fn window_command(name: &str, argc: u64) -> bool {
    exact_core_plan::appkit_command(name)
        || (argc == 0 && matches!(name, "focus" | "requestFullscreen"))
}

/// Only a bare focus() brings a window forward. Named focus targets a field.
pub fn plan_uses_window_commands(p: &Plan) -> bool {
    exact_core_plan::any_command(p, |name, argc| {
        window_command(name, argc) || closes_window(name, argc)
    })
}

fn closes_window(name: &str, argc: u64) -> bool {
    name == "close" && argc == 0
}

/// Whether an action closes its window. `close("id")` closes a dialog instead. Only a Mac takes
/// this from its host commands.
pub fn plan_closes_window(p: &Plan) -> bool {
    exact_core_plan::any_command(p, closes_window)
}

/// Host commands share one ordered drain (LLP 1258.001 D3).
pub fn plan_uses_host_commands(p: &Plan) -> bool {
    let drained = exact_core_plan::any_command(p, |name, argc| {
        matches!(
            name,
            "restartSession"
                | "setScheme"
                | "setSelectionRange"
                | "removeAllRanges"
                | "flashScrollIndicators"
        ) || name.starts_with(exact_plan::MOTION_THEN)
            || field_command(name, argc)
            || window_command(name, argc)
    });
    drained || p.uses_text_ranges()
}

pub fn plan_restarts_session(plan: &Plan) -> bool {
    exact_core_plan::calls_command(plan, "restartSession")
}

/// Whether `p` invokes `setScheme(...)`.
pub fn plan_uses_set_scheme(p: &Plan) -> bool {
    exact_core_plan::calls_command(p, "setScheme")
}

/// Whether `p` invokes `openWindow(...)`.
pub fn plan_uses_open_window(p: &Plan) -> bool {
    exact_core_plan::calls_command(p, "openWindow")
}

/// Whether an action or a link of `p` can open another window of the app, on a host that opens the
/// addresses with `schemes` in the browser.
pub fn plan_opens_windows(p: &Plan, schemes: &[&str]) -> bool {
    plan_uses_open_window(p) || plan_links_windows(p, schemes)
}

/// As [`plan_opens_windows`], by a link alone.
pub fn plan_links_windows(p: &Plan, schemes: &[&str]) -> bool {
    use exact_core_plan::{opens_apart, opens_browser};
    p.nodes
        .iter()
        .any(|node| opens_apart(p, &node, schemes) && !opens_browser(p, &node, schemes))
}

/// Whether `p` can start a second Android activity: a route declares `window=`, an action
/// calls `openWindow`, or a link asks for a new window.
pub fn plan_opens_android_windows(p: &Plan) -> bool {
    !p.route_windows.is_empty()
        || plan_uses_open_window(p)
        || exact_core_plan::native_tables::plan_uses_android_window_links(p)
}

/// Whether `p` declares any `color-scheme` binding (`Table::ColourScope` scheme override).
pub fn plan_uses_color_scheme(p: &Plan) -> bool {
    binds_style(p, &[StyleId::ColorScheme])
}

/// Whether `p` declares any `accent-color` binding (`Table::ColourScope` accent override).
pub fn plan_uses_accent_color(p: &Plan) -> bool {
    binds_style(p, &[StyleId::AccentColor])
}

/// Whether an `accent-color` in `p` can reach a colour role. A product reads a role only by a name
/// or a metric in its plan.
pub(crate) fn follows_accent(p: &Plan) -> bool {
    use exact_kernel_style::style::{metrics, roles};
    let follows = |name: &str| {
        roles::role(name).is_some_and(|id| {
            [false, true]
                .iter()
                .any(|&mac| roles::takes_accent(id, mac))
        })
    };
    let named = |text: &str| {
        follows(text)
            || metrics::sheet(text).is_some_and(|sheet| {
                crate::METRIC_COLUMNS.iter().any(|&column| {
                    matches!(sheet.value(column), metrics::MetricValue::Text(name) if follows(name))
                })
            })
    };
    plan_uses_accent_color(p) && p.strings.iter().any(named)
}

pub fn plan_uses_head(p: &Plan) -> bool {
    p.nodes.iter().any(|n| n.node_type == NodeType::Head as u8)
}

pub fn plan_uses_status_bar_style(p: &Plan) -> bool {
    p.bindings
        .unique_iter()
        .any(|b| b.is_prop(PropId::StatusBarStyle) || b.is_prop(PropId::NavigationBarStyle))
}

pub fn plan_uses_hit_slop(p: &Plan) -> bool {
    use exact_core_plan::presentation::slop_edge;
    p.bindings
        .unique_iter()
        .any(|b| b.style_id().and_then(slop_edge).is_some())
}

pub fn plan_uses_text_decoration(p: &Plan) -> bool {
    p.bindings
        .unique_iter()
        .any(|b| b.is_style(StyleId::TextDecorationLine) && word_binding_active(p, &b, active_text))
}

pub fn binds_style(p: &Plan, styles: &[StyleId]) -> bool {
    p.bindings
        .unique_iter()
        .any(|b| styles.iter().any(|&id| b.is_style(id)))
}

/// Only baked colours can name a role. The release parser for open values reads sRGB pairs.
pub fn plan_paints_accent(p: &Plan) -> bool {
    use crate::style::{ios_literal, metric_literal_colours};
    use exact_core_plan::paint::PaintValue::{Accent, AccentRole};
    use exact_core_plan::{guarded_forms, literal_value, Declaration, Declaration::Paint};
    let _batch = crate::style::theme_batch::enter(p);
    let accent = |d: Declaration| {
        let tints = |d: &_| matches!(d, Paint(op) if matches!(op.value, Accent(_) | AccentRole(_)));
        d.in_modes().iter().any(tints)
    };
    p.bindings.unique_iter().any(|b| {
        let field = b.style_id().and_then(|id| field(id.name()));
        if !matches!(field, Some(PaintField::Background | PaintField::Border(_))) {
            return false;
        }
        if let Some(v) = literal_value(p, &b) {
            return ios_literal(p, &b, &v).is_some_and(accent)
                || crate::METRIC_COLUMNS
                    .iter()
                    .any(|&col| metric_literal_colours(p, &b, &v, col).is_some_and(accent));
        }
        guarded_forms::<{ crate::STYLE_CHOICES }>(p, &b, ios_literal)
            .is_some_and(|forms| forms.into_iter().any(|(_, d)| accent(d)))
    })
}

/// The system colours that text and boxes name, each one plus its role in the schema. Where state
/// decides, these are the tokens of the design and the names in the expression. A role that the
/// design replaces or that follows the tint is no system colour.
pub fn system_backgrounds(p: &Plan) -> std::collections::BTreeSet<u8> {
    let bindings = p.bindings.unique_iter().filter(|b| {
        matches!(
            b.style_id(),
            Some(
                StyleId::BackgroundColor
                    | StyleId::TextColor
                    | StyleId::BorderColorTop
                    | StyleId::BorderColorRight
                    | StyleId::BorderColorBottom
                    | StyleId::BorderColorLeft
            )
        )
    });
    system_colours(p, bindings, false)
}

/// The UIKit properties that a state-bound SVG fill or stroke can select.
pub fn system_vector_paints(p: &Plan) -> std::collections::BTreeSet<u8> {
    let bindings = p.bindings.unique_iter().filter(|b| {
        matches!(b.style_id(), Some(StyleId::Fill | StyleId::Stroke)) && b.direct_text(p).is_none()
    });
    system_colours(p, bindings, false)
}

/// Only a window that can draw a selected item needs to refresh on key changes.
pub fn appkit_selection_colours(p: &Plan) -> bool {
    let bindings = p
        .bindings
        .iter()
        .filter(|b| b.is_style(StyleId::TextColor) || b.is_style(StyleId::BackgroundColor));
    system_colours(p, bindings, true).into_iter().any(|role| {
        exact_kernel_style::style::roles::role_of(role - 1).is_some_and(|r| r.window_selection())
    })
}

/// Roles that AppKit resolves on the surface itself or as the current colour of a drawing.
pub fn appkit_system_colours(p: &Plan, drawing: bool) -> std::collections::BTreeSet<u8> {
    let property = if drawing {
        StyleId::TextColor
    } else {
        StyleId::BackgroundColor
    };
    let bindings = p
        .nodes
        .iter()
        .filter(|n| !drawing || n.node_type == NodeType::Svg as u8)
        .flat_map(|n| node_bindings(p, &n))
        .filter(|b| b.is_style(property));
    system_colours(p, bindings, true)
}

fn system_colours(
    p: &Plan,
    bindings: impl Iterator<Item = BindingsRow>,
    appkit: bool,
) -> std::collections::BTreeSet<u8> {
    use crate::style::{parse_with_roles, Roles};
    use exact_core_plan::{guarded_forms, literal_value};
    use exact_kernel_style::style::roles;
    let read = |p: &Plan, b: &BindingsRow, v: &Value| parse_with_roles(p, b, v, Roles::Scene);
    let _batch = crate::style::theme_batch::enter(p);
    let mut found = Vec::new();
    for b in bindings {
        if let Some(v) = literal_value(p, &b) {
            found.extend(read(p, &b, &v));
        } else if let Some(forms) = guarded_forms::<{ crate::STYLE_CHOICES }>(p, &b, read) {
            found.extend(forms.into_iter().map(|(_, form)| form));
        } else {
            let names = exact_core_plan::theme_css_colours(p);
            found.extend(names.filter_map(|(name, _)| read(p, &b, &Value::str(name))));
            let mut fallback = |_: &Value, form| {
                found.push(form);
                Some(())
            };
            crate::open_colours::open_roles(p, &b, read, &mut fallback, false);
        }
    }
    let system = |&role: &u8| {
        roles::role_of(role - 1).is_some_and(|row| {
            (appkit || !row.ios.starts_with('@'))
                && crate::style::fixed_role_pair(p, row.name).is_none()
        })
    };
    let mut colours = std::collections::BTreeSet::new();
    for declaration in found.iter().flat_map(crate::Declaration::in_modes) {
        #[cfg(exact_theme_modes)]
        if let crate::Declaration::Set(crate::StyleValue::ModeColor(row, true)) = declaration {
            let row = &p.theme[usize::from(*row) - 1];
            use exact_core_plan::modes::{slices, INK};
            for name in slices(p, row) {
                if let Some(role) = read(p, &INK, &Value::str(name))
                    .as_ref()
                    .and_then(crate::style_entries::colour_role)
                    .filter(system)
                {
                    colours.insert(role);
                }
            }
        }
        if let Some(role) = crate::style_entries::colour_role(declaration).filter(system) {
            colours.insert(role);
        }
    }
    colours
}

fn each_expanded(p: &Plan, b: &BindingsRow, value: &Value, check: impl Fn(&Value) -> bool) -> bool {
    use exact_kernel_style::style::metrics;
    if !b.written && value.as_str().and_then(metrics::sheet).is_some() {
        return crate::METRIC_COLUMNS.iter().all(|&column| {
            crate::style::in_column(p, b, value, column)
                .as_ref()
                .is_some_and(&check)
        });
    }
    check(value)
}

fn all_closed<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    allow_identical_arms: bool,
    check: &dyn Fn(&BindingsRow, &Value) -> bool,
) -> bool {
    exact_core_plan::binding_closed_values_with::<SELECT>(p, b, allow_identical_arms, |v| {
        each_expanded(p, b, &v, |ev| check(b, ev)).then_some(())
    })
    .is_some()
}

// Admission and palette selection both need the winning declarations on each side.
#[derive(Clone, Copy, Default)]
struct Edge {
    style: Option<BindingsRow>,
    width: Option<BindingsRow>,
    ink: Option<BindingsRow>,
}

fn edges(p: &Plan, node: &exact_plan::NodesRow) -> ([Edge; 4], Option<BindingsRow>) {
    let mut sides = [Edge::default(); 4];
    let mut text = None;
    for b in node_bindings(p, node) {
        let Some(id) = b.style_id() else { continue };
        let prop = exact_core_plan::style_operand(id);
        if id == StyleId::TextColor {
            text = Some(b);
        } else if let Some(i) = prop.and_then(|v| v.border_style_side()) {
            sides[i].style = Some(b);
        } else if let Some(i) = prop.and_then(|v| v.border_width_side()) {
            sides[i].width = Some(b);
        } else if let Some(PaintField::Border(i)) = field(id.name()) {
            sides[i as usize].ink = Some(b);
        }
    }
    (sides, text)
}

// A longhand can replace just one component of the shorthand. Require the
// same three expressions on every side before relaxing the pattern check.
fn plain_list_borders(p: &Plan) -> bool {
    let parts = |e: Edge| [e.style, e.width, e.ink].map(|part| part.map(|b| b.expr));
    p.looks.is_empty()
        && p.theme.is_empty()
        && p.nodes.iter().all(|node| {
            let sides = edges(p, &node).0.map(parts);
            sides.iter().all(|s| s == &sides[0])
                && match sides[0] {
                    [None, None, None] => true,
                    [Some(style), Some(width), Some(ink)] => {
                        exact_core_plan::plain_list_border(p, style, width, ink)
                    }
                    _ => false,
                }
        })
}

/// An unresolved border style can draw a pattern after the initial paint.
pub fn plan_uses_border_patterns(p: &Plan) -> bool {
    p.bindings.unique_iter().any(border_pattern(p))
}

fn border_pattern(p: &Plan) -> impl FnMut(BindingsRow) -> bool + '_ {
    use crate::{Declaration::*, StyleValue::Keyword};
    use exact_scene::KernelBorderStyle as Style;

    let mut list = None;
    let plain = move |b: &BindingsRow, v: &Value| match crate::style::parse(p, b, v) {
        Some(Clear) => true,
        Some(Set(Keyword(k))) => matches!(
            Style::of(k.into()),
            Some(Style::None | Style::Hidden | Style::Solid | Style::Inset)
        ),
        _ => false,
    };
    move |b| {
        b.style_id()
            .and_then(exact_core_plan::style_operand)
            .and_then(|prop| prop.border_style_side())
            .is_some()
            && !all_closed::<0>(p, &b, true, &plain)
            && !*list.get_or_insert_with(|| plain_list_borders(p))
    }
}

/// Whether `p` can emit `Table::ColourRoles` or `ColourScope.accent` at runtime (`P9`, `P13`).
///
/// Delegates declaration parsing to [`crate::style::parse_with_roles`] (`P11`) and enumerates
/// closed binding outcomes with the same border guards as the product links. Returns `false`
/// for `apps/hello` and apps using only fixed/literal colours so they carry zero dynamic-colour
/// host bytes, failing closed (`true`) on open/non-literal colour expressions, metric roles,
/// theme tokens that are bound to a role or not a literal colour in every mode, and drawn border
/// sides without a provably literal colour.
pub fn plan_uses_colour_roles(p: &Plan) -> bool {
    use crate::paint::{
        PaintField::{Fill, Stroke},
        PaintValue,
    };
    use crate::style::{parse_with_roles, parse_with_roles_and_themes, Roles};
    use crate::Declaration::{Clear, Paint, Set};
    use exact_core::style_ir::StyleValue::{Color, ColorPair, Factor, Keyword};
    #[cfg(exact_theme_modes)]
    use exact_core_plan::modes;
    use StyleId as K;

    let theme_needs_role = |raw: &str| -> bool {
        let trimmed = raw.trim();
        p.theme.iter().any(|row| {
            let role = p.str(row.role);
            let matches_row = p.str(row.name).eq_ignore_ascii_case(trimmed)
                || (!role.is_empty() && role.eq_ignore_ascii_case(trimmed));
            if !matches_row {
                return false;
            }
            #[cfg(exact_theme_modes)]
            if modes::follows(p, &row) {
                return modes::slices(p, &row).any(|text| !crate::style::own_colour(text));
            }
            let fixed = if row.kind == 0 {
                crate::style::theme_colour_value(p, trimmed)
            } else {
                exact_core_plan::theme_fixed_literal(p, trimmed)
            };
            row.slices.len != 0 || !role.is_empty() || fixed.is_none()
        })
    };
    let parse_checked = |b: &BindingsRow, v: &Value| {
        if matches!(v, Value::Option(None)) {
            return Some(Clear);
        }
        if v.as_str().is_some_and(theme_needs_role) {
            return None;
        }
        let (decl, read) = parse_with_roles_and_themes(p, b, v, Roles::Scene)?;
        (!read.iter().any(|name| theme_needs_role(name))).then_some(decl)
    };
    let ink = |d: &crate::Declaration| match d {
        Set(Color(_) | ColorPair(_)) => true,
        #[cfg(exact_theme_modes)]
        Set(exact_core::style_ir::StyleValue::ModeColor(_, role)) => !role,
        _ => false,
    };
    let literal_ink =
        |b: &BindingsRow, v: &Value| parse_checked(b, v).is_some_and(|declared| ink(&declared));
    let role_free = |b: &BindingsRow, v: &Value| {
        let free = |d: &crate::Declaration| match d {
            Clear => true,
            Paint(op) => matches!(
                (op.field, op.value),
                (_, PaintValue::Pair(_) | PaintValue::None) | (Fill | Stroke, PaintValue::Current)
            ),
            _ => ink(d),
        };
        parse_checked(b, v).is_some_and(|declared| declared.in_modes().iter().all(free))
    };
    let shadow = |b: &BindingsRow, v: &Value| parse_checked(b, v).is_some();
    for b in p.bindings.unique_iter() {
        match b.style_id() {
            Some(K::BackgroundColor | K::TextColor | K::TintColor | K::Fill | K::Stroke) => {
                if !all_closed::<0>(p, &b, true, &role_free) {
                    return true;
                }
            }
            Some(K::AccentColor) => return true,
            Some(K::BoxShadow | K::TextShadow | K::Filter)
                if !all_closed::<{ exact_core_plan::GUARD_CALLS }>(p, &b, true, &shadow) =>
            {
                return true
            }
            _ => {}
        }
    }

    let silent = |b: &BindingsRow, v: &Value| {
        matches!(
            parse_with_roles(p, b, v, Roles::Scene),
            Some(Clear | Set(Keyword(0 | 1)))
        )
    };
    // The box inspector can prove zero width and inset shading only from literals.
    let zero = |b: BindingsRow| {
        let d = binding_literal_value(p, &b).and_then(|v| parse_checked(&b, &v));
        matches!(d, Some(Set(Factor(bits))) if f32::from_bits(bits) == 0.)
    };
    p.nodes.iter().any(|node| {
        let (sides, text) = edges(p, &node);
        let fixed_text = text.is_some_and(|b| {
            binding_literal_value(p, &b)
                .is_some_and(|v| each_expanded(p, &b, &v, |ev| literal_ink(&b, ev)))
        });
        sides.into_iter().any(|edge| {
            let Some(style) = edge.style else {
                return false;
            };
            if edge.width.is_some_and(zero) || all_closed::<0>(p, &style, true, &silent) {
                return false;
            }
            let inset = binding_literal_value(p, &style).is_some_and(|v| {
                matches!(
                    parse_with_roles(p, &style, &v, Roles::Scene),
                    Some(Set(Keyword(3)))
                )
            });
            let fallback = fixed_text || inset;
            let Some(ink) = edge.ink else {
                return !fallback;
            };
            let safe = |b: &BindingsRow, v: &Value| {
                let fixed = |d: &crate::Declaration| match d {
                    Clear => fallback,
                    Paint(op) => match op.value {
                        PaintValue::Pair(_) => true,
                        PaintValue::Current => fallback,
                        PaintValue::None => inset,
                        _ => false,
                    },
                    _ => false,
                };
                parse_checked(b, v).is_some_and(|declared| declared.in_modes().iter().all(fixed))
            };
            // Without a fixed fallback the product must recognise distinct colour arms.
            !all_closed::<{ crate::STYLE_CHOICES }>(p, &ink, fallback, &safe)
        })
    })
}

/// Whether `p` declares any `<dialog>`, `role="alertdialog"`, `popover`, `commandfor`,
/// `popovertarget`, or imperative `showModal`/`close` dialog commands (`P9`, `P11`).
pub fn plan_uses_dialogs(p: &Plan) -> bool {
    exact_core_plan::dialog_commands_required(p) || exact_core_plan::needs_dialogs(p)
}

/// The primary flag alone needs no measurements from Android.
pub fn android_pointer_facts(plan: &Plan) -> bool {
    plan.optional_fields("PointerEvent")
        .any(|name| !matches!(name, "isPrimary" | "characterRange" | "samples"))
}

/// The canvas uses the same coordinate conversion on contact and on hover.
pub fn android_pointer_events(plan: &Plan) -> bool {
    exact_core_plan::pointer_events(plan) || plan.handlers.iter().any(|h| plan.hover_pointer(h))
}

/// Whether a long press or a right click does something: an action, or a menu it opens.
pub fn plan_uses_context_menus(p: &Plan) -> bool {
    p.handlers
        .iter()
        .any(|h| h.event == exact_plan::EventKind::Contextmenu)
        || p.bindings
            .unique_iter()
            .any(|b| b.is_prop(PropId::ContextPopover))
}

/// Whether a modal route in `p` declares the heights at which its sheet rests.
pub fn plan_uses_route_sheets(p: &Plan) -> bool {
    p.routes
        .iter()
        .any(|route| p.sheet_stops(route).next().is_some())
}

fn video_nodes(p: &Plan) -> impl Iterator<Item = exact_plan::NodesRow> + '_ {
    let video = NodeType::Video as u8;
    p.nodes
        .iter()
        .filter(move |n| n.node_type == video && !exact_core_plan::native_tables::is_audio(p, n))
}

/// Whether `p` declares a video. Audio uses the same node with a different semantic tag.
pub fn plan_uses_video(p: &Plan) -> bool {
    video_nodes(p).next().is_some()
}

/// A closed choice of foreground policies does not need the playback service.
pub fn may_continue_video(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    node_bindings(plan, node)
        .filter(|b| b.is_prop(PropId::AudiovisualBackgroundPlaybackPolicy))
        .last()
        .is_some_and(|b| {
            let mut continues = false;
            let closed = exact_core_plan::closed_string_words(plan, &b, |word| {
                continues |= word == "continuesIfPossible";
            });
            !closed || continues
        })
}

/// Whether Android links the playback service. The `playback` session covers every `audio`, and a
/// video asks for it with its own policy.
pub fn android_background_playback(
    plan: &Plan,
    session: Option<&str>,
) -> Result<bool, &'static str> {
    let video = video_nodes(plan).any(|node| may_continue_video(plan, &node));
    let playback = session == Some("playback");
    if video && !playback {
        return Err("For audiovisualBackgroundPlaybackPolicy to continue on Android, set audio_session to playback in app.json or use pauses.");
    }
    Ok(playback && (video || exact_core_plan::native_tables::uses_audio(plan)))
}

/// Whether a player can name a picture for the system's controls.
pub fn plan_uses_media_artwork(p: &Plan) -> bool {
    p.bindings
        .unique_iter()
        .any(|b| b.is_prop(PropId::MediaArtwork) && b.direct_text(p) != Some(""))
}

pub fn app_background_playback(plan: &Plan, path: &std::path::Path) -> Result<bool, String> {
    if !plan_uses_video(plan) && !exact_core_plan::native_tables::uses_audio(plan) {
        return Ok(false);
    }
    android_background_playback(
        plan,
        crate::native::app_manifest(path)?["audio_session"].as_str(),
    )
    .map_err(String::from)
}

/// The root state and sources selected for the Android picture store. Contract
/// identifiers contain neither commas nor spaces, so this is one build argument.
pub fn android_picture_cache(
    plan: &Plan,
    path: &std::path::Path,
) -> Result<Option<String>, String> {
    let manifest = crate::native::app_manifest(path)?;
    let Some(cache) = manifest.pointer("/host/android/pictureCache") else {
        return Ok(None);
    };
    let account = cache["account"].as_str().unwrap_or_default();
    let sources: Vec<String> = serde_json::from_value(cache["sources"].clone())
        .map_err(|_| "List picture sources in host.android.pictureCache.sources.")?;
    exact_core_plan::picture_cache::check(plan, account, &sources)?;
    Ok(Some(format!("{account},{}", sources.join(","))))
}

/// The `audio_session` of an app whose sounds an Android host must play.
pub fn app_sound_session(plan: &Plan, path: &std::path::Path) -> Result<Option<String>, String> {
    if !exact_core_plan::sounds_required(plan) {
        return Ok(None);
    }
    let manifest = crate::native::app_manifest(path)?;
    match manifest["audio_session"].as_str().unwrap_or("ambient") {
        session @ ("ambient" | "playback" | "playback-mix") => {
            let fast = manifest["host"]["android"]["fastSound"] == true;
            Ok(Some(if fast {
                format!("{session}+fast")
            } else {
                session.into()
            }))
        }
        other => Err(format!(
            "audio_session in app.json is {other}. Use ambient, playback or playback-mix."
        )),
    }
}

/// Whether a video in `p` can ask a host for native playback controls (`P9`).
pub fn plan_uses_video_controls(p: &Plan) -> bool {
    video_control_sites(p).next().is_some()
}

/// The video `controls` bindings that are not the literal `false`.
pub fn video_control_sites(p: &Plan) -> impl Iterator<Item = exact_core_plan::AdmissionSite> + '_ {
    video_nodes(p)
        .flat_map(|n| n.bindings.iter())
        .filter(move |&id| {
            exact_core_plan::native_tables::requests_playback_controls(p, &p.binding(id))
        })
        .map(exact_core_plan::AdmissionSite::Binding)
}

/// Whether an element hears what the layout made of it: its size, or that its text is cut.
pub fn plan_uses_resize(p: &Plan) -> bool {
    use exact_plan::EventKind::{Resize, Truncationchange};
    p.handlers
        .iter()
        .any(|h| matches!(h.event, Resize | Truncationchange))
}

pub fn plan_uses_composition_start(p: &Plan) -> bool {
    p.handlers
        .iter()
        .any(|h| h.event == exact_plan::EventKind::Compositionstart)
}

pub fn plan_uses_composition_end(p: &Plan) -> bool {
    p.handlers
        .iter()
        .any(|h| h.event == exact_plan::EventKind::Compositionend)
}

/// Whether `p` hears an end of a composition, or that an `input` is in the middle of one.
/// One Android observer serves all three.
pub fn plan_uses_composition(p: &Plan) -> bool {
    plan_uses_composition_start(p) || plan_uses_composition_end(p) || p.reads_composing()
}

/// Whether an action of `p` takes the `FocusEvent`, which names the other element of the move.
pub fn plan_uses_focus_pairs(p: &Plan) -> bool {
    use exact_plan::EventKind::{Blur, Focus, Focusin, Focusout};
    let focus = |h: &&exact_plan::HandlersRow| matches!(h.event, Focus | Blur | Focusin | Focusout);
    p.takes_record(p.handlers.iter().filter(focus), 0, |_| true)
}

/// Whether `p` declares any editor with literal `field-sizing="content"` (`LLP 1245.001`, `P9`).
pub fn plan_uses_growing_textarea(p: &Plan) -> bool {
    p.nodes
        .iter()
        .any(|node| exact_core_plan::Site::growing_textarea(p, &node))
}

/// Whether `p` declares any `input` that wraps its value (`LLP 1245.001` D4).
pub fn plan_uses_vertical_input(p: &Plan) -> bool {
    p.nodes
        .iter()
        .any(|node| exact_core_plan::vertical_input(p, &node))
}

/// Whether `p` declares any `NativeView` node (app-owned or package-owned custom view).
pub fn plan_uses_native_views(p: &Plan) -> bool {
    let native_view = NodeType::NativeView as u8;
    p.nodes.iter().any(|n| n.node_type == native_view)
}

/// A native view can get all its children from conditional or repeated sites.
pub fn plan_uses_native_slots(p: &Plan) -> bool {
    p.nodes
        .iter()
        .filter_map(|node| node.parent)
        .chain(exact_core_plan::mount_parents(p))
        .any(|id| p.node(id).node_type == NodeType::NativeView as u8)
}

/// A text node can own inline runs directly or through a dynamic child site.
pub fn plan_uses_paragraphs(p: &Plan) -> bool {
    p.nodes
        .iter()
        .filter_map(|node| node.parent)
        .chain(exact_core_plan::mount_parents(p))
        .any(|id| p.node(id).node_type == NodeType::Text as u8)
}

/// Whether `p` declares any inline `<svg>` vector node (`vectors.bin`).
pub fn plan_uses_vectors(p: &Plan) -> bool {
    p.nodes.iter().any(|n| n.node_type == NodeType::Svg as u8)
}

pub use exact_core_plan::{plan_uses_hrefs, plan_uses_inline_controls, plan_uses_link_role};

/// The only member of a constant gesture dataset. Conditional values and
/// additional properties require a host that can rebind the whole program.
pub fn literal_gesture<'a>(p: &'a Plan, b: &exact_plan::BindingsRow) -> Option<&'a str> {
    let mut ops = exact_plan::bytecode::instructions_of(p.read_code_at(b.expr).0);
    let key = ops.next()?.ok()?;
    let value = ops.next()?.ok()?;
    let build = ops.next()?.ok()?;
    if key.op != Opcode::Str
        || value.op != Opcode::Str
        || build.op != Opcode::NativeProps
        || build.args[0] != 1
        || ops.next()?.ok()?.op != Opcode::Return
        || ops.next().is_some()
        || p.strings.get(usize::try_from(key.args[0]).ok()?)? != "exact-gesture"
    {
        return None;
    }
    let text = p.strings.get(usize::try_from(value.args[0]).ok()?)?;
    (!text.trim().is_empty()).then_some(text)
}

/// Whether `p` declares any non-`"none"` `translate` binding on a node not guaranteed to be
/// gesture-owned (`PropId::Dataset` unconditionally setting only `"exact-gesture"`).
///
/// Mirrors `core-engine` `publication.rs`: gesture-owned nodes do not project into `Table::Transform`.
pub fn plan_uses_standalone_translate(p: &Plan) -> bool {
    p.nodes.iter().any(|node| {
        let has_gesture = node_bindings(p, &node)
            .filter(|b| b.is_prop(PropId::Dataset))
            .last()
            .is_some_and(|b| literal_gesture(p, &b).is_some());
        if has_gesture {
            return false;
        }
        node_bindings(p, &node).any(|b| {
            // Standalone translations also accept numeric literals.
            has_style_value(p, &b, TRANSLATIONS)
                && crate::literal_value(p, &b).is_none_or(|v| v.as_str().is_none_or(active_text))
        })
    })
}

/// Select the Android transform table when a painted node reads a translation, a planar angle or
/// a pivot, or when scrolling can move a sticky box.
/// A box with a gesture needs it only if its translation can have a percentage.
pub fn plan_uses_android_transforms(plan: &Plan) -> bool {
    let mut bindings = plan.bindings.iter().enumerate();
    plan_uses_box_lists(plan)
        || plan_uses_standalone_translate(plan)
        || bindings.any(|(i, b)| crate::open_lengths::moves_by_percent(plan, i, &b, true))
        || exact_core_plan::presentation::uses_planar_rotation(plan)
        || plan.bindings.unique_iter().any(|b| {
            b.is_style(StyleId::TransformOrigin)
                || b.is_style(StyleId::PositionType) && any_word(plan, &b, |word| word == "sticky")
        })
}

/// Whether `p` declares any active `-exact-scroll-edge-effect` binding (`LLP 1172.002` E7, `P9` opt-in).
pub fn plan_uses_scroll_edge(p: &Plan) -> bool {
    use exact_kernel_style::generated::{SafeAreaEdges, ScrollEdgeEffect};
    p.bindings.unique_iter().any(|b| match b.style_id() {
        Some(StyleId::ScrollEdgeEffectHidden) => any_word(p, &b, |w| {
            SafeAreaEdges::bits(w).is_some_and(|bits| bits != 0)
        }),
        Some(StyleId::ScrollEdgeEffect) => any_word(p, &b, |w| {
            ScrollEdgeEffect::parse_style(w).is_some_and(|code| code != 0)
        }),
        _ => false,
    })
}

/// Whether `p` declares pull-to-refresh (`refresh=` handler or `refreshing=` prop)
/// on any `<scroll>` (`ScrollView`) or `<list>` (`List`) node (`P9`).
pub fn plan_uses_refresh(p: &Plan) -> bool {
    p.nodes
        .iter()
        .filter(|node| exact_core_plan::is_refresh_owner(node.node_type))
        .any(|node| {
            let hears = |id| p.handler(id).event == exact_plan::EventKind::Refresh;
            let shows = |id| exact_core_plan::native_tables::binding_is_refreshing(p, id);
            node.handlers.iter().any(hears) || node.bindings.iter().any(shows)
        })
}

pub fn plan_uses_large_text(p: &Plan) -> bool {
    p.resources.iter().any(|row| {
        p.str(row.source) == "exactViewport"
            && p.field_index(row.ty, "accessibilityTextSize").is_some()
    })
}

pub fn plan_uses_reduced_motion(p: &Plan) -> bool {
    p.resources.iter().any(|row| {
        p.str(row.source) == "exactViewport"
            && p.field_index(row.ty, "prefersReducedMotion").is_some()
    }) || exact_core_plan::visibility::has_changing_panel(p)
}
