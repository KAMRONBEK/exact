//! The plan schema owns row names and header presence. The kernel schema owns
//! the ordinals inside node and binding rows. Only their names enter this crate.
use exact_schema::{NodeType, PropId, StyleId, SCHEMA_DIGEST};
use serde_json::Value;
use std::{env, fmt::Write, fs, path::PathBuf};

#[path = "src/optional.rs"]
mod optional;
#[path = "src/paint_field.rs"]
mod paint_field;
#[path = "../../plan/build/product.rs"]
mod product;

fn accessibility_actions() -> bool {
    opens_any_plan() || env::var_os("CARGO_CFG_EXACT_ACCESSIBILITY_ACTIONS").is_some()
}

fn writing_suggestions() -> bool {
    env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
        || env::var_os("CARGO_CFG_EXACT_WRITING_SUGGESTIONS").is_some()
}

fn properties(confirm_leave: bool) -> impl Iterator<Item = PropId> {
    let interest = env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
        || env::var_os("CARGO_CFG_EXACT_INTEREST").is_some();
    let window = env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
        || env::var_os("CARGO_CFG_EXACT_WINDOW_REQUESTS").is_some();
    let invokers = opens_invokers() || env::var_os("CARGO_CFG_EXACT_INVOKERS").is_some();
    let writing = writing_suggestions();
    PropId::ALL
        .into_iter()
        .filter(move |&id| writing || id != PropId::WritingTools)
        .filter(move |&id| confirm_leave || id != PropId::ConfirmLeave)
        .filter(|&id| {
            id != PropId::ListRotor
                || opens_any_plan()
                || env::var_os("CARGO_CFG_EXACT_LIST_ROTORS").is_some()
        })
        .filter(|&id| {
            id != PropId::GlassUnion
                || opens_any_plan()
                || env::var_os("CARGO_CFG_EXACT_GLASS_UNIONS").is_some()
        })
        .filter(|&id| id != PropId::AccessibilityAction || accessibility_actions())
        .filter(move |&id| interest || id != PropId::Interestfor)
        .filter(move |&id| {
            window || !matches!(id, PropId::Screencapture | PropId::Screenbrightness)
        })
        .filter(move |&id| {
            invokers
                || !matches!(
                    id,
                    PropId::AccessibilityActions | PropId::AccessibilityDetails
                )
        })
}

/// Builds that are not made for one plan always resolve the buttons an element names.
fn opens_invokers() -> bool {
    env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
        || env::var_os("CARGO_CFG_EXACT_CORE_DYNAMIC").is_some()
}

// Shared development engines accept catalogs. Fixed products and mobile
// session archives select the reader with the app's locale slot.
fn localized() -> bool {
    env::var_os("CARGO_CFG_EXACT_LOCALIZED").is_some()
        || (env::var_os("CARGO_CFG_EXACT_HOST_APPKIT").is_none() && opens_any_plan())
}

fn opens_any_plan() -> bool {
    optional::opens_any_plan(
        env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_some(),
        &env::var("CARGO_CFG_TARGET_OS").unwrap(),
    )
}

// A tool checks and links plans for every host. A device archive reads radial and
// layered backgrounds only when its app paints one (LLP 1066).
fn gradient_layers() -> bool {
    let set = |name: &str| env::var_os(format!("CARGO_CFG_EXACT_{name}")).is_some();
    let device = matches!(
        env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("ios" | "android")
    ) || env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32")
        || (set("HOST_APPKIT") && set("CORE_PRODUCT"));
    set("BACKGROUND_LAYERS") || !device
}

/// The styles that a run's face carries beside `tabular-nums`.
const FACE_OPTIONS: [StyleId; 3] = [
    StyleId::FontVariantCaps,
    StyleId::SymbolVariant,
    StyleId::AllowsTightening,
];

macro_rules! admission {
    (
        lowered { $($prop:ident => $rule:expr,)* }
        refused { $($no:ident,)* }
        native_readers { $(($bit:literal, [$($reader:ident),*]),)* }
        scene_readers { $(($scene_bit:literal, [$($scene_reader:ident),*]),)* }
        native_tables { $($shown:ident,)* }
        scene_nodes { $($node:ident => $kind:ident,)* }
        inline_sides { $($side:ident => $edge:ident,)* }
        constructs { $(($key:literal, $lower:expr),)* }
        unread { $($unread:ident,)* }
        plain_text_none { $($none:ident $(=> uikit($uikit_node:ident))?,)* }
        property_guards { $(($property:ident, $read:ident),)* }
        guards { $(($guarded:ident, $call:ident),)* }
        lists { $(($list:literal, $list_rule:expr),)* }
        mutation_work { $($mutation:literal,)* }
        native { $($native:literal,)* }
        localized { $($locale:literal,)* }
        appkit_selection { $($selection:literal,)* }
        field_events { $($field:literal,)* }
    ) => {
        fn styles() -> Vec<StyleId> {
            let [inline, grid_rows, order, text_fit, face_options, text_limit, numerals, decoration_ink, fits] = product::style_readers();
            let views = product::marked("exact_view_timelines", product::code_links::VIEW_TIMELINES);
            let stroke = opens_any_plan() || env::var_os("CARGO_CFG_EXACT_TEXT_LINE_INK").is_some();
            StyleId::ALL.into_iter()
                .filter(|id| stroke || !matches!(id, StyleId::TextStrokeWidth | StyleId::TextStrokeColor))
                .filter(|id| views || !matches!(id, StyleId::ViewTimelineName | StyleId::ViewTimelineAxis | StyleId::ViewTimelineInset))
                .filter(|id| grid_rows || *id != StyleId::GridTemplateRows)
                .filter(|id| order || *id != StyleId::Order)
                .filter(|id| text_fit || *id != StyleId::Fit)
                .filter(|id| face_options || !FACE_OPTIONS.contains(id))
                .filter(|id| text_limit || *id != StyleId::MaxTextSize)
                .filter(|id| numerals || *id != StyleId::ContentTransition)
                .filter(|id| decoration_ink || !matches!(id, StyleId::TextDecorationColor | StyleId::TextUnderlineOffset))
                .filter(|id| fits || *id != StyleId::ViewThatFits)
                .filter(|id| inline || ![$(StyleId::$side),*].contains(id))
                .collect()
        }

        fn admission(styles: &[StyleId], image_nodes: bool, native: bool, field_events: bool, metadata: bool, dates: bool, results: bool, confirm_leave: bool) -> String {
            let mut out = String::from("pub(crate) const SUPPORT: &[(&str, Lower)] = &[\n");
            let mut keys = Vec::new();
            let mut emit = |key: &str, rule: &str| {
                keys.push(key.to_owned());
                writeln!(out, "({key:?}, {rule}),").unwrap();
            };
            // A property with no row of its own is carried as a column of the schema's
            // kind for it: its ordinal and kind, in ordinal order.
            let mut carried = std::collections::BTreeMap::new();
            let no_std = env::var_os("CARGO_CFG_EXACT_CORE_NO_STD").is_some();
            for prop in properties(confirm_leave) {
                if prop == PropId::ImageSource && !image_nodes {continue;}
                let rule = match prop {
                    $(PropId::$prop => stringify!($rule),)*
                    PropId::NavigationDetent | PropId::NavigationGrabber if no_std => continue,
                    p if [$(PropId::$no),*].contains(&p) => continue,
                    p if native && [$(PropId::$shown),*].contains(&p) => continue,
                    $($(PropId::$scene_reader if native && !metadata => continue,)*)*
                    // The kernel's table of attribute lengths: a value outside a
                    // property's grammar is unset by the current engine. Coordinate
                    // endpoints (`x1`/`y1`/`x2`/`y2`) are carried as columns so inline
                    // `<svg><line>` shapes admit and bake cleanly without layout boxes.
                    p if p.svg_attribute_length_spec().is_some()
                        && !matches!(p, PropId::X1 | PropId::Y1 | PropId::X2 | PropId::Y2) =>
                    {
                        continue;
                    }
                    p => {
                        carried.insert(p as u16, p.kind() as u8);
                        continue;
                    }
                };
                emit(&format!("prop.{}", prop.name()), rule);
            }
            let host_tool = env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none();
            let lists = host_tool || env::var_os("CARGO_CFG_EXACT_BOX_TRANSFORMS").is_some();
            let vectors = host_tool || env::var_os("CARGO_CFG_EXACT_VECTORS").is_some();
            let inset = host_tool || env::var_os("CARGO_CFG_EXACT_INSET_CLIP").is_some();
            let clips = host_tool || env::var_os("CARGO_CFG_EXACT_VECTOR_CLIPS").is_some();
            let gradients = host_tool || env::var_os("CARGO_CFG_EXACT_VECTOR_GRADIENTS").is_some();
            let field = if vectors {
                paint_field::field::<true>
            } else {
                paint_field::field::<false>
            };
            let appkit = env::var_os("CARGO_CFG_EXACT_HOST_APPKIT").is_some();
            let modes = product::marked("exact_theme_modes", product::code_links::THEME_MODES);
            for &id in styles {
                let name = id.name();
                // Mounting reads this table without a host, so only an AppKit build parses it.
                if matches!(id, StyleId::Cursor | StyleId::FontSmoothing) && !appkit {
                    emit(&format!("style.{name}"), "Metadata");
                    continue;
                }
                // A product reads the lists of an `svg` from its vector catalogue.
                if id == StyleId::Transform && !lists {
                    continue;
                }
                let text = match id {
                    $(StyleId::$side => Some(stringify!($edge)),)*
                    StyleId::LineHeight => Some("LINE_HEIGHT"),
                    StyleId::FontStyle => Some("FONT_STYLE"),
                    StyleId::FontVariantNumeric => Some("FONT_VARIANT_NUMERIC"),
                    StyleId::FontFamily => Some("FONT_FAMILY"),
                    StyleId::Mode if modes => Some("MODE"),
                    _ => None,
                };
                if let Some(prop) = text {
                    emit(&format!("style.{name}"), &format!("Style(P::{prop})"));
                } else if field(name).is_some_and(|f| host_tool || native || !f.is_timeline()) {
                    emit(&format!("style.{name}"), &format!("Paint({})", id as u16));
                }
            }
            let geometry = env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
                || env::var_os("CARGO_CFG_EXACT_GEOMETRY_OBSERVERS").is_some();
            let localized = localized();
            let grid_rows = styles.contains(&StyleId::GridTemplateRows);
            let order = styles.contains(&StyleId::Order);
            let text_fit = styles.contains(&StyleId::Fit);
            let face_options = styles.contains(&StyleId::FontVariantCaps);
            let text_limit = styles.contains(&StyleId::MaxTextSize);
            let decoration_ink = styles.contains(&StyleId::TextDecorationColor);
            $(if (localized || !matches!($key, "header.locale" | "table.locales" | "table.texts"))
                && (results || $key != "table.route_results")
                && (dates || $key != "table.date_styles")
                && (geometry || !matches!($key, "handlers.event.resize" | "handlers.event.intersect" | "handlers.event.truncationchange"))
                && (grid_rows || $key != "style.grid_template_rows")
                && (order || $key != "style.order")
                && (text_fit || $key != "style.fit")
                && (face_options || !matches!($key, "style.font_variant_caps" | "style.symbol_variant" | "style.allows_tightening"))
                && (text_limit || $key != "style.max_text_size")
                && (styles.contains(&StyleId::ContentTransition) || $key != "style.content_transition")
                && (decoration_ink || !matches!($key, "style.text_decoration_color" | "style.text_underline_offset"))
                && (styles.contains(&StyleId::ViewThatFits) || $key != "style.view_that_fits")
                && (image_nodes || $key != "node.Image")
                && (vectors && !lists || $key != "style.transform")
                && (clips || !matches!($key, "node.SvgClipPath" | "node.SvgMask" | "style.svg_mask"))
                && (clips || inset || $key != "style.clip_path")
                && (gradients || !matches!($key, "node.SvgLinearGradient" | "node.SvgRadialGradient" | "node.SvgStop" | "style.stop_color" | "style.stop_opacity"))
                && (clips || gradients || $key != "node.SvgDefs") {
                emit($key, stringify!($lower));
            })*
            if modes {
                for key in ["command.setMode", "table.axes", "table.theme_slices"] {
                    emit(key, "Metadata");
                }
            }
            if native { $(emit($native, "Metadata");)* }
            if metadata || !native {
                $(emit(&format!("node.{}", NodeType::$node.name()), concat!("Node(LayoutKind::", stringify!($kind), ")"));)*
            }
            if field_events { $(emit($field, "Metadata");)* }
            out.push_str("];\n");
            let props: Vec<_> = properties(confirm_leave).map(|v| (v as u16, v.name())).collect();
            binding_index(&mut out, &keys, "prop", &props);
            let rows: Vec<_> = styles.iter().map(|&v| (v as u16, v.name())).collect();
            binding_index(&mut out, &keys, "style", &rows);
            binding_index(&mut out, &keys, "node", &NodeType::ALL.map(|v| (v as u16, v.name())));
            writeln!(out, "pub(crate) const VISIBILITY_ID: u16 = {};\npub(crate) const VISIBILITY_KEY: &str = \"style.{}\";",
                HIDDEN_TEXT_STYLE as u16, HIDDEN_TEXT_STYLE.name()).unwrap();
            out.push_str("#[cfg(exact_native)] pub(crate) fn native_reader(prop: u16) -> u8 { match prop {\n");
            let field_length = env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
                || env::var_os("CARGO_CFG_EXACT_FIELD_LENGTH").is_some();
            let accessory = env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
                || env::var_os("CARGO_CFG_EXACT_KEYBOARD_ACCESSORY").is_some();
            let writing = writing_suggestions();
            let readers = |out: &mut String| {
                $($(if match PropId::$reader {
                    PropId::Maxlength => field_length,
                    PropId::KeyboardContext => env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none() || env::var_os("CARGO_CFG_EXACT_KEYBOARD_CONTEXT").is_some(),
                    PropId::KeyboardAccessory => accessory,
                    PropId::WritingSuggestions | PropId::WritingTools => writing,
                    _ => true,
                } {
                    writeln!(out, "{} => {},", PropId::$reader as u16, $bit).unwrap();
                })*)*
            };
            if native {
                readers(&mut out);
            }
            if metadata {
                $($(writeln!(out, "{} => {},", PropId::$scene_reader as u16, $scene_bit).unwrap();)*)*
            }
            out.push_str("_ => 0, } }\n");
            out.push_str("pub(crate) fn native_reader_for(prop: u16, metadata: bool) -> u8 { match prop {\n");
            readers(&mut out);
            $($(writeln!(out, "{} if metadata => {},", PropId::$scene_reader as u16, $scene_bit).unwrap();)*)*
            out.push_str("_ => 0, } }\n");
            writeln!(out, "pub const WEB_POSITION: &str = {WEB_POSITION:?};").unwrap();
            writeln!(out, "pub const DELIVERY_CHECK: &str = {DELIVERY_CHECK:?};\npub const DELIVERY_CHECK_KEY: &str = \"command.{DELIVERY_CHECK}\";").unwrap();
            writeln!(out, "pub(crate) const LIST_SELECTION: &str = {LIST_SELECTION:?};").unwrap();
            writeln!(out, "pub const PAGE_ZOOM_COMMAND: &str = {PAGE_ZOOM_COMMAND:?};").unwrap();
            writeln!(out, "pub(crate) const ROOT_FONT_COMMAND: &str = {ROOT_FONT_COMMAND:?};\npub(crate) const ROOT_FONT_KEY: &str = \"command.{ROOT_FONT_COMMAND}\";").unwrap();
            writeln!(out, "pub(crate) const APPKIT_WHEEL_EVENTS: &[&str] = &{APPKIT_WHEEL_EVENTS:?};").unwrap();
            out.push_str("pub(crate) const LIST_SUPPORT: &[(&str, Lower)] = &[\n");
            $(writeln!(out, "({:?}, {}),", $list, stringify!($list_rule)).unwrap();)*
            out.push_str("];\n");
            out.push_str("pub(crate) const MUTATION_WORK: &[&str] = &[\n");
            $(writeln!(out, "{:?},", $mutation).unwrap();)*
            out.push_str("];\n");
            out.push_str("pub(crate) const CARRIED: &[(u16, u8)] = &[\n");
            for (id, kind) in carried {
                writeln!(out, "({id}, {kind}),").unwrap();
            }
            out.push_str("];\n");
            writeln!(out, "pub(crate) const LOCALIZED: &[&str] = &{:?};", &[$($locale),*]).unwrap();
            writeln!(out, "pub(crate) const APPKIT_SELECTION: &[&str] = &{:?};", &[$($selection),*]).unwrap();
            unread(&mut out, &[$(StyleId::$unread),*], &[$(StyleId::$none),*]);
            out.push_str("pub(crate) fn uikit_none(node: u8, style: u16) -> bool { match style {\n");
            $($(writeln!(out, "{} => node == {},", StyleId::$none as u16, NodeType::$uikit_node as u8).unwrap();)?)*
            out.push_str("_ => false, } }\n");
            out.push_str("pub(crate) const PROPERTY_GUARDS: &[(u16, u64)] = &[\n");
            $(writeln!(out, "({}, exact_plan::Stdlib::{} as u64),", PropId::$property as u16, stringify!($read)).unwrap();)*
            out.push_str("];\n");
            out.push_str("pub(crate) const GUARD_CALLS: &[(u16, exact_plan::Stdlib)] = &[\n");
            $(writeln!(out, "({}, exact_plan::Stdlib::{}),", StyleId::$guarded as u16, stringify!($call)).unwrap();)*
            out.push_str("];\n");
            out
        }
    };
}
include!("tables/admission.in");

// Keep the admission table authoritative. A hole or an unlinked row indexes past its end.
fn binding_index(out: &mut String, keys: &[String], kind: &str, rows: &[(u16, &str)]) {
    let missing = keys.len();
    let len = rows.iter().map(|r| usize::from(r.0) + 1).max().unwrap_or(0);
    let mut index = vec![missing; len];
    let mut unlinked = String::new();
    for &(id, name) in rows {
        let key = format!("{kind}.{name}");
        if let Some(rule) = keys.iter().position(|k| k == &key) {
            index[id as usize] = rule;
        } else if kind == "style" {
            index[id as usize] = missing + unlinked.len();
            unlinked.push_str(name);
            unlinked.push('\0');
        }
    }
    if kind == "style" {
        writeln!(out, "const UNLINKED_STYLES: &str = {unlinked:?};").unwrap();
    }
    let table = kind.to_uppercase();
    writeln!(out, "const {table}_RULES: &[u16] = &{index:?};").unwrap();
}

/// Only a product with a generated list of kinds needs the admission check.
fn update_kinds() {
    println!("cargo:rustc-check-cfg=cfg(exact_update_kinds)");
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    let linked = match env::var_os("EXACT_CORE_LINKS").map(PathBuf::from) {
        Some(links) => {
            println!("cargo:rerun-if-changed={}", links.display());
            fs::read_to_string(links)
                .expect("read the generated core links")
                .contains(product::code_links::KINDS)
        }
        None => opens_any_plan(),
    };
    if linked {
        println!("cargo:rustc-cfg=exact_update_kinds");
    }
}

fn main() {
    product::marked(
        "exact_pointer_capture",
        product::code_links::POINTER_CAPTURE,
    );
    println!("cargo:rustc-check-cfg=cfg(exact_platform_paint)");
    product::marked("exact_font_leading", product::code_links::FONT_LEADING);
    product::marked("exact_action_calls", product::code_links::ACTION_CALLS);
    product::marked("exact_swipe_groups", product::code_links::SWIPE_GROUPS);
    product::marked("exact_layout_reads", product::code_links::LAYOUT_READS);
    product::marked("exact_leaf_refresh", product::code_links::LEAF_REFRESH);
    product::marked("exact_dialog_rows", product::code_links::DIALOG_ROWS);
    product::marked("exact_out_of_flow", product::code_links::OUT_OF_FLOW);
    println!("cargo:rustc-check-cfg=cfg(exact_box_transforms)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_frames)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_bar_styles)");
    println!("cargo:rustc-check-cfg=cfg(exact_hover_look)");
    println!("cargo:rustc-check-cfg=cfg(exact_focus_look)");
    println!("cargo:rustc-check-cfg=cfg(exact_modal_blur)");
    println!("cargo:rustc-check-cfg=cfg(exact_access_disabled)");
    println!("cargo:rustc-check-cfg=cfg(exact_access_sets)");
    println!("cargo:rustc-check-cfg=cfg(exact_field_decorations)");
    println!("cargo:rustc-check-cfg=cfg(exact_file_error)");
    println!("cargo:rustc-check-cfg=cfg(exact_show_picker)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_file_drops)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_file_drops)");
    println!("cargo:rustc-check-cfg=cfg(exact_inline_atoms)");
    println!("cargo:rustc-check-cfg=cfg(exact_vertical_input)");
    println!("cargo:rustc-check-cfg=cfg(exact_window_requests)");
    println!("cargo:rustc-check-cfg=cfg(exact_atom_press)");
    println!("cargo:rustc-check-cfg=cfg(exact_live_options)");
    let confirm_leave = product::marked("exact_confirm_leave", product::code_links::CONFIRM_LEAVE);
    product::marked("exact_visit_visible", product::code_links::VISIT_VISIBLE);
    product::marked("exact_visit_status", product::code_links::VISIT_STATUS);
    product::fixed_boxes();
    product::marked("exact_format_hours", product::code_links::FORMAT_HOURS);
    product::marked(
        "exact_visibility_motion",
        product::code_links::VISIBILITY_MOTION,
    );
    product::marked(
        "exact_visibility_keyframes",
        product::code_links::VISIBILITY_KEYFRAMES,
    );
    product::marked("exact_live_time", product::code_links::LIVE_TIME);
    product::marked("exact_transitions", product::code_links::TRANSITIONS);
    product::marked("exact_first_day", product::code_links::FIRST_DAY);
    update_kinds();
    product::marked("exact_accent_roles", product::code_links::ACCENT_ROLES);
    product::marked("exact_corner_math", "corner_math::<Offsets>(");
    product::marked("exact_translate_math", product::code_links::TRANSLATE_MATH);
    println!("cargo:rustc-check-cfg=cfg(exact_localized)");
    println!("cargo:rustc-check-cfg=cfg(exact_locale_choice)");
    if localized() {
        println!("cargo:rustc-cfg=exact_localized");
        product::marked("exact_locale_choice", product::code_links::LOCALE_CHOICE);
    }
    println!("cargo:rustc-check-cfg=cfg(exact_positions)");
    println!("cargo:rustc-check-cfg=cfg(exact_invokers)");
    println!("cargo:rustc-check-cfg=cfg(exact_popover_side)");
    println!("cargo:rustc-check-cfg=cfg(exact_font_smoothing)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_line_ink)");
    println!("cargo:rustc-check-cfg=cfg(exact_popovers)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_popover)");
    println!("cargo:rustc-check-cfg=cfg(exact_popover_anchor)");
    println!("cargo:rustc-check-cfg=cfg(exact_interest)");
    if opens_invokers() {
        println!("cargo:rustc-cfg=exact_invokers");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_literal_timers)");
    println!("cargo:rerun-if-changed=tables/admission.in");
    println!("cargo:rerun-if-changed=src/paint_field.rs");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let schema = "../../plan/tables/format.json";
    println!("cargo:rerun-if-changed={schema}");
    let mut format: Value = serde_json::from_slice(&fs::read(schema).unwrap()).unwrap();
    assert_eq!(format["formatVersion"], 7);
    let mut out = format!("pub const KERNEL_DIGEST: u64 = {SCHEMA_DIGEST};\n");
    style_aliases(&mut out);
    // The native provider and the test clock both deliver the notification event slice.
    let notifications = "../../modules/registry/declarations/notifications.json";
    println!("cargo:rerun-if-changed={notifications}");
    let package: Value = serde_json::from_slice(&fs::read(notifications).unwrap()).unwrap();
    let provider = package["name"].as_str().unwrap();
    writeln!(out, "pub const NOTIFICATIONS_PACKAGE: &str = {provider:?};").unwrap();
    let mut emitted = Vec::new();
    for (name, stream) in package["streams"].as_object().unwrap() {
        let contract = &stream["contract"];
        if contract["kind"] != "event" {
            continue;
        }
        let slice = &package["slices"][stream["slice"].as_str().unwrap()];
        let supports = |host: &str| {
            package["targetRefusals"][host].is_null() && slice["targetRefusals"][host].is_null()
        };
        emitted.push((
            provider,
            name,
            contract["hold"].as_u64().unwrap(),
            supports("ios"),
            supports("macos"),
        ));
    }
    writeln!(
        out,
        "#[cfg(any(not(exact_core_product), feature = \"app-modules\"))]\n\
         pub const EMITTED: &[(&str, &str, u32, bool, bool)] = &{emitted:?};"
    )
    .unwrap();
    // Only names are needed at admission. The links already carry each column's values.
    let bases: Vec<_> = exact_schema::SCALE.iter().map(|row| row.name).collect();
    writeln!(out, "pub const BASE_LENGTHS: &[&str] = &{bases:?};").unwrap();
    let nodes = NodeType::ALL.map(|v| (v as u16, v.name()));
    names(&mut out, "NODES", nodes);
    let scene = "../../scene/tables/scene.json";
    println!("cargo:rerun-if-changed={scene}");
    let table: Value = serde_json::from_slice(&fs::read(scene).unwrap()).unwrap();
    let heading = rows(&table["tables"])
        .find(|r| r["name"] == "Heading")
        .unwrap();
    let level = rows(&heading["fields"]).find(|f| f[0] == "level").unwrap();
    let bounds = &level[2];
    writeln!(out, "pub const HEADING_LEVEL: [u32; 2] = {bounds};").unwrap();
    println!("cargo:rustc-check-cfg=cfg(exact_delivery_check)");
    println!("cargo:rustc-check-cfg=cfg(exact_selection_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_composition)");
    println!("cargo:rustc-check-cfg=cfg(exact_paste)");
    println!("cargo:rustc-check-cfg=cfg(exact_keyboard_context)");
    println!("cargo:rustc-check-cfg=cfg(exact_keyboard_accessory)");
    println!("cargo:rustc-check-cfg=cfg(exact_writing_suggestions)");
    println!("cargo:rustc-check-cfg=cfg(exact_audio_reports)");
    println!("cargo:rustc-check-cfg=cfg(exact_media_seek)");
    println!("cargo:rustc-check-cfg=cfg(exact_canvas_capture)");
    println!("cargo:rustc-check-cfg=cfg(exact_show_file)");
    println!("cargo:rustc-check-cfg=cfg(exact_motion_transaction)");
    println!("cargo:rustc-check-cfg=cfg(exact_motion_results)");
    if env::var_os("CARGO_FEATURE_MOTION_RESULTS").is_some() {
        println!("cargo:rustc-cfg=exact_motion_results");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_video_picture)");
    println!("cargo:rustc-check-cfg=cfg(exact_forget)");
    println!("cargo:rustc-check-cfg=cfg(exact_reveal_results)");
    println!("cargo:rustc-check-cfg=cfg(exact_swipe_toggles)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_ranges)");
    println!("cargo:rustc-check-cfg=cfg(exact_url_results)");
    println!("cargo:rustc-check-cfg=cfg(exact_restart_session)");
    println!("cargo:rustc-check-cfg=cfg(exact_share_results)");
    println!("cargo:rustc-check-cfg=cfg(exact_scroll_metrics)");
    println!("cargo:rustc-check-cfg=cfg(exact_point_reads)");
    println!("cargo:rustc-check-cfg=cfg(exact_page_scroll)");
    println!("cargo:rustc-check-cfg=cfg(exact_range_frames)");
    println!("cargo:rustc-check-cfg=cfg(exact_geometry_observers)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_before_unload)");
    println!("cargo:rustc-check-cfg=cfg(exact_mounted_reports)");
    println!("cargo:rerun-if-env-changed=EXACT_DESKTOP_REPORTS");
    // A shared runner has no plan at build time. An app link knows whether
    // its close listener can read a mounted report.
    if env::var_os("CARGO_CFG_EXACT_MAC_REPORTS").is_some()
        || (env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
            && env::var("EXACT_DESKTOP_REPORTS").as_deref() != Ok("0"))
    {
        println!("cargo:rustc-cfg=exact_mounted_reports");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_mac_relaunch)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_text_export)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_meter)");
    println!("cargo:rustc-check-cfg=cfg(exact_document_commands)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_lost)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_export_check)");
    println!("cargo:rustc-check-cfg=cfg(exact_button_metrics)");
    println!("cargo:rustc-check-cfg=cfg(exact_date_metrics)");
    println!("cargo:rustc-check-cfg=cfg(exact_copy_image)");
    println!("cargo:rustc-check-cfg=cfg(exact_activities)");
    println!("cargo:rustc-check-cfg=cfg(exact_core_product)");
    println!("cargo:rustc-check-cfg=cfg(exact_background_layers)");
    println!("cargo:rustc-check-cfg=cfg(gradient_layers)");
    if gradient_layers() {
        println!("cargo:rustc-cfg=gradient_layers");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_inset_clip)");
    println!("cargo:rustc-check-cfg=cfg(exact_vector_clips)");
    println!("cargo:rustc-check-cfg=cfg(exact_vector_gradients)");
    println!("cargo:rustc-check-cfg=cfg(exact_core_dynamic)");
    println!("cargo:rustc-check-cfg=cfg(exact_section_reorder)");
    println!("cargo:rustc-check-cfg=cfg(exact_tile_reorder)");
    println!("cargo:rustc-check-cfg=cfg(exact_no_section_rows)");
    println!("cargo:rustc-check-cfg=cfg(exact_field_length)");
    println!("cargo:rustc-check-cfg=cfg(exact_editor_find)");
    println!("cargo:rustc-check-cfg=cfg(exact_apple_hint_size)");
    println!("cargo:rustc-check-cfg=cfg(exact_apple_hint_choices)");
    println!("cargo:rustc-check-cfg=cfg(exact_field_graphemes)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_table)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_paragraph_menus)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_type_select)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_strip)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_pins)");
    if opens_any_plan() {
        println!("cargo:rustc-cfg=exact_list_pins");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_window_rotors)");
    if opens_any_plan() && env::var_os("CARGO_CFG_EXACT_NATIVE").is_some() {
        println!("cargo:rustc-cfg=exact_window_rotors");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_list_selection)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_primary)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_text)");
    if opens_any_plan() {
        println!("cargo:rustc-cfg=exact_list_text");
        println!("cargo:rustc-cfg=exact_list_selection");
        println!("cargo:rustc-cfg=exact_list_primary");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_text_root)");
    println!("cargo:rustc-check-cfg=cfg(exact_native)");
    println!("cargo:rustc-check-cfg=cfg(exact_scene_admission)");
    let native = env::var_os("CARGO_CFG_EXACT_NATIVE").is_some();
    let metadata = native && env::var_os("CARGO_CFG_EXACT_SCENE_ADMISSION").is_some();
    let field_events = native && env::var_os("CARGO_CFG_EXACT_CANVAS_FIELD_EVENTS").is_some();
    let images = env::var_os("CARGO_CFG_EXACT_CANVAS_IMAGES").is_some();
    let vectors = env::var_os("CARGO_CFG_EXACT_VECTORS").is_some();
    let image_nodes =
        images && (!vectors || env::var_os("CARGO_CFG_EXACT_VECTOR_IMAGES").is_some());
    let styles = styles();
    let selected = product::selected("../../plan");
    fs::write(
        output.join("admission.rs"),
        admission(
            &styles,
            image_nodes,
            native,
            field_events,
            metadata,
            selected.dates,
            selected.route_results,
            confirm_leave,
        ),
    )
    .unwrap();
    writeln!(out, "pub const IMAGE_NODES: bool = {image_nodes};").unwrap();
    let keyboards: Vec<_> = rows(&table["field_traits"]["keyboard"])
        .flat_map(|row| row[0].as_str().unwrap().split_ascii_whitespace())
        .collect();
    writeln!(out, "pub const KEYBOARDS: &[&str] = &{keyboards:?};").unwrap();
    out.push_str("pub const ROLES: &[(&str, u32)] = &[");
    for (i, role) in rows(&table["roles"]).enumerate() {
        for token in
            std::iter::once(&role["name"]).chain(role["aliases"].as_array().into_iter().flatten())
        {
            writeln!(out, "({:?}, {i}),", token.as_str().unwrap()).unwrap();
        }
    }
    out.push_str("];\n");
    // The scene's accessibility states a property authors: the property's ordinal, the
    // state's bit, and the word a string property holds for it (a boolean property holds
    // the state when it is true and the word is empty, or when it is false and the word is "false").
    let mut states = Vec::new();
    for (bit, state) in rows(&table["states"]).enumerate() {
        let Some(prop) = state["prop"].as_str() else {
            continue;
        };
        if state["feature"] == "mac_table" && env::var_os("CARGO_CFG_EXACT_MAC_TABLE").is_none() {
            continue;
        }
        let id = PropId::ALL.into_iter().find(|p| p.name() == prop);
        let id = id.expect("a state's property is in the kernel schema") as u16;
        if id == PropId::AccessibilityDisabled as u16
            && !opens_any_plan()
            && env::var_os("CARGO_CFG_EXACT_ACCESS_DISABLED").is_none()
        {
            continue;
        }
        let word = state["word"].as_str().unwrap_or_default();
        if id == PropId::AccessibilityAction as u16 {
            assert!(exact_schema::AccessibilityAction::from_name(word).is_some());
            if !accessibility_actions() {
                continue;
            }
        }
        states.push((id, 1u32 << bit, word));
    }
    states.sort_unstable();
    writeln!(out, "pub const STATES: &[(u16, u32, &str)] = &{states:?};").unwrap();
    // The two properties a host reads as a node's flags.
    writeln!(
        out,
        "pub const FLAGS: [u16; 2] = [{}, {}];",
        PropId::Focusable as u16,
        PropId::Disabled as u16,
    )
    .unwrap();
    // The valued state's bit, and the properties a range's value is read from: ARIA's
    // current value, minimum and maximum.
    let valued = rows(&table["states"]).position(|state| state["name"] == "valued");
    writeln!(
        out,
        "pub const VALUED: u32 = {};\npub const RANGE: [u16; 3] = [{}, {}, {}];",
        1u32 << valued.expect("the scene has a valued state"),
        PropId::AccessibilityValueNow as u16,
        PropId::AccessibilityValueMin as u16,
        PropId::AccessibilityValueMax as u16,
    )
    .unwrap();
    names(
        &mut out,
        "PROPS",
        properties(confirm_leave).map(|v| (v as u16, v.name())),
    );
    // Tests compare the product's admission keys with every schema row.
    out.push_str("#[cfg(test)]\n");
    names(
        &mut out,
        "STYLES",
        styles.into_iter().map(|v| (v as u16, v.name())),
    );
    let tables = format["tables"].as_array_mut().unwrap();
    if !selected.zones {
        tables.retain(|t| t["name"] != "time_zones");
    }
    if !selected.dates {
        tables.retain(|t| t["name"] != "date_styles");
    }
    if !selected.dials {
        tables.retain(|t| t["name"] != "dials");
    }
    if !selected.restoration_state {
        tables.retain(|t| t["name"] != "restoration_state");
    }
    if !selected.kept_mutations {
        tables.retain(|t| t["name"] != "kept_mutations");
    }
    if !selected.surface_colors {
        tables.retain(|t| t["name"] != "surface_colors");
    }
    if !selected.functions {
        tables.retain(|t| t["function_extension"] != true);
    }
    if !selected.field_defaults {
        tables.retain(|t| t["default_extension"] != true);
    }
    if !selected.live {
        tables.retain(|t| t["live_extension"] != true);
    }
    if !selected.timeouts {
        tables.retain(|t| t["timeout_extension"] != true);
    }
    if env::var_os("CARGO_CFG_EXACT_LITERAL_TIMERS").is_some() {
        tables.retain(|t| t["timer_extension"] != true);
    }
    let page_tables: Vec<_> = tables
        .iter()
        .filter(|row| row["paginated_extension"] == true)
        .map(|row| format!("table.{}", row["name"].as_str().unwrap()))
        .collect();
    writeln!(out, "pub const PAGE_TABLES: &[&str] = &{page_tables:?};").unwrap();
    out.push_str("pub fn header(p: &Plan, visit: &mut dyn FnMut(&str)) {\n");
    for field in rows(&format["header"]) {
        let key = field["name"].as_str().unwrap();
        let active = match field["codec"].as_str().unwrap() {
            "string" => format!("!p.{key}.is_empty()"),
            opt if opt.starts_with("opt:") => format!("p.{key}.is_some()"),
            unknown => panic!("declare header presence for {unknown}"),
        };
        writeln!(out, "if {active} {{visit(\"header.{key}\");}}").unwrap();
    }
    out.push_str("}\n");
    let mut module_features = String::new();
    out.push_str("pub fn features(p: &Plan, visit: &mut dyn FnMut(&str, &str)) {\n");
    for row in rows(&format["tables"]) {
        let table = row["name"].as_str().unwrap();
        let mut body = String::new();
        for field in rows(&row["fields"]) {
            let key = field["name"].as_str().unwrap();
            let codec = field["codec"].as_str().unwrap();
            let label = format!("{table}.{key}");
            if codec.starts_with("enum:") && !matches!(table, "bindings" | "stack_members") {
                writeln!(body, "visit(\"{label}.\", r.{key}.name());").unwrap();
            } else if let Some(condition) = semantic_presence(table, key) {
                writeln!(body, "if {condition} {{visit({label:?}, \"\");}}").unwrap();
            } else if matches!(
                table,
                "resources" | "routes" | "timers" | "modules" | "mutations" | "sequences" | "slots"
            ) {
                let condition = match codec {
                    "bool" => format!("r.{key}"),
                    "bytes" | "code" => format!("r.{key}.len != 0"),
                    s if s.starts_with("opt:") => format!("r.{key}.is_some()"),
                    s if s.starts_with("range:") => format!("!r.{key}.is_empty()"),
                    "u16" | "u32" => format!("r.{key} != 0"),
                    "str" if matches!(key, "pages" | "request" | "sync" | "substitute") => {
                        format!("!p.str(r.{key}).is_empty()")
                    }
                    "u8" if key == "wait" => {
                        writeln!(
                            body,
                            "if r.wait != 0 {{visit(\"{label}.\", &r.wait.to_string());}}"
                        )
                        .unwrap();
                        continue;
                    }
                    _ => continue,
                };
                writeln!(body, "if {condition} {{visit({label:?}, \"\");}}").unwrap();
            }
        }
        if table == "modules" {
            module_features = body;
        } else if !body.is_empty() {
            let id = table.to_ascii_uppercase();
            writeln!(out, "if !cfg!(exact_text_root) || exact_plan::input::TEXT_ROOT_TABLES & (1 << exact_plan::table_id::{id}) != 0 {{ for r in p.{table}.iter() {{ {body} }} }}").unwrap();
        }
    }
    out.push_str("}\n");
    writeln!(out, "pub fn module_features(p: &Plan, r: &exact_plan::ModulesRow, visit: &mut dyn FnMut(&str, &str)) {{ {module_features} }}").unwrap();
    fs::write(output.join("catalog.rs"), out).unwrap();
}

/// The style rows with no unit. Each has a selection bit and a function of its own that
/// knows its key, so that a product whose links do not select the row holds none of it
/// and a link map names the row a product does hold. The whole table is the generator's
/// and the dynamic loader's.
fn unread(out: &mut String, web: &[StyleId], text: &[StyleId]) {
    // Web-only styles keep bits 9 and 10. Bits 11 through 25 select other links.
    let rows = [web, text].concat();
    let bit = |at: usize| {
        let shift = if at < web.len() {
            9 + at
        } else {
            26 + at - web.len()
        };
        1u32.checked_shl(shift as u32)
            .expect("a bit per unread row")
    };
    let text_mask = (web.len()..rows.len()).fold(0, |mask, at| mask | bit(at));
    writeln!(out, "pub(crate) const PLAIN_TEXT_NONE: u32 = {text_mask};").unwrap();
    let all = (0..rows.len()).fold(0, |all, at| all | bit(at));
    writeln!(out, "pub(crate) const UNREAD_ROWS: u32 = {all};").unwrap();
    out.push_str("pub(crate) const UNREAD: &[(&str, u16, u32)] = &[\n");
    for (at, id) in rows.iter().enumerate() {
        writeln!(
            out,
            "(\"style.{}\", {}, {}),",
            id.name(),
            *id as u16,
            bit(at)
        )
        .unwrap();
    }
    out.push_str("];\npub(crate) mod unread {\n");
    for id in &rows {
        let name = id.name();
        writeln!(
            out,
            "#[inline(never)] pub(crate) fn {name}(key: &str) -> bool {{ key == \"style.{name}\" }}"
        )
        .unwrap();
    }
    out.push_str("}\n#[inline(always)] pub(crate) fn unread_key<const SELECT: u32>(rows: u32, key: &str) -> bool {\nfalse");
    for (at, id) in rows.iter().enumerate() {
        let (bit, name) = (bit(at), id.name());
        write!(
            out,
            " || (SELECT & {bit} != 0 && rows & {bit} != 0 && unread::{name}(key))"
        )
        .unwrap();
    }
    out.push_str("\n}\n#[inline(always)] pub(crate) fn unread_style<const ROWS: u32>(style: u16) -> bool {\nfalse");
    for (at, id) in rows.iter().enumerate() {
        write!(
            out,
            " || (ROWS & {} != 0 && style == {})",
            bit(at),
            *id as u16
        )
        .unwrap();
    }
    out.push_str("\n}\n");
}

fn rows(value: &Value) -> std::slice::Iter<'_, Value> {
    value.as_array().expect("schema array").iter()
}

/// Use the first Contract name for a single row. Only spellings that differ
/// from the hyphenated field name need space in an update diagnostic.
fn style_aliases(out: &mut String) {
    enum AttrTarget {
        Styles(&'static [StyleId]),
        Shorthand,
        Flex,
    }
    macro_rules! define_style_names {
        ($(($name:literal, $prov:literal, $target:expr),)*) => {
            &[$(($name, $target),)*]
        };
    }
    println!("cargo:rerun-if-changed=../../contract/lower/src/style_rows.rs");
    const ROWS: &[(&str, AttrTarget)] = include!("../../contract/lower/src/style_rows.rs");
    let mut first = std::collections::BTreeMap::new();
    for (name, target) in ROWS {
        if let AttrTarget::Styles([id]) = target {
            first.entry(*id).or_insert(*name);
        }
    }
    names(
        out,
        "STYLE_ALIASES",
        first.into_iter().filter_map(|(id, name)| {
            (id.name().replace('_', "-") != name).then_some((id as u16, name))
        }),
    );
}

fn names(out: &mut String, group: &str, rows: impl IntoIterator<Item = (u16, &'static str)>) {
    let rows: std::collections::BTreeMap<_, _> = rows.into_iter().collect();
    writeln!(out, "pub const {group}: &[(u16, &str)] = &[").unwrap();
    for (id, name) in rows {
        writeln!(out, "({id}, {name:?}),").unwrap();
    }
    out.push_str("];\n");
}

// These options have a presence rule beyond their field's wire codec.
fn semantic_presence(table: &str, key: &str) -> Option<&'static str> {
    Some(match (table, key) {
        ("fetches", "method") => r#"p.str(r.method) != "GET""#,
        ("fetches", "params") => "!r.params.is_empty()",
        ("fetches", "headers") => "!r.headers.is_empty()",
        ("fetches", "body") => "!p.str(r.body).is_empty()",
        ("fetches", "document") => r#"p.str(r.body) == "graphql""#,
        ("fetches", "pointer") => "!p.str(r.pointer).is_empty()",
        ("timers" | "sequences", "gate") => "r.gated",
        ("timers" | "sequences", "key") => "r.keyed",
        _ => return None,
    })
}
