mod export;

/// The names of every `cfg` in the source that the three image archives share.
const CFGS: &[&str] = &[
    "exact_access_disabled",
    "exact_access_focus",
    "exact_access_options",
    "exact_access_sets",
    "exact_advisory",
    "exact_app_calls",
    "exact_backdrop_colour",
    "exact_platform_paint",
    "exact_apple_canvas",
    "exact_apple_markdown",
    "exact_apple_world",
    "exact_back_fence",
    "exact_box_edges",
    "exact_canvas_images",
    "exact_choice_keys",
    "exact_core_no_std",
    "exact_core_product",
    "exact_dialogs",
    "exact_field_decorations",
    "exact_hatches",
    "exact_host_appkit",
    "exact_hover_look",
    "exact_focus_look",
    "exact_inline_atoms",
    "exact_inset_clip",
    "exact_keyboard_context",
    "exact_glass_unions",
    "exact_list_rotors",
    "exact_mac_combobox",
    "exact_mac_presenter_title",
    "exact_mac_type_select",
    "exact_motion_transaction",
    "exact_native",
    "exact_no_scene_colours",
    "exact_popovers",
    "exact_route_motion",
    "exact_scene_admission",
    "exact_scroll_clip",
    "exact_scroll_zoom",
    "exact_image_fade",
    "exact_shared_labels",
    "exact_shortcuts",
    "exact_slider_limits",
    "exact_suggestions",
    "exact_text_language",
    "exact_text_root",
    "exact_text_line_ink",
    "exact_text_size_limit",
    "exact_tier2_text",
    "exact_vectors",
];

fn main() {
    for name in CFGS {
        println!("cargo:rustc-check-cfg=cfg({name})");
    }
    println!("cargo:rustc-check-cfg=cfg(feature, values(\"shown-archive\"))");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for name in [
        "snapshot",
        "revision",
        "observation",
        "inset_clip",
        "scroll_clip",
        "hover_look",
        "focus_look",
        "scroll_zoom",
        "image_fade",
        "box_edges",
        "language",
        "sliders",
        "keyboard_context",
        "glass_unions",
        "list_rotors",
        "combobox",
        "route_motion",
        "motion_transaction",
        "suggestions",
        "line_ink",
        "text_sizes",
    ] {
        let source = format!("../src/{name}.rs");
        println!("cargo:rerun-if-changed={source}");
        let text = std::fs::read_to_string(source).unwrap();
        let generated = export::exports(&text).expect("native image export generation");
        std::fs::write(out.join(format!("{name}.rs")), generated).unwrap();
    }
}
