use std::{env, fs, path::PathBuf};

#[path = "../../plan/build/product.rs"]
mod product;

/// Without a product's links the engine accepts every plan.
fn family_headings() -> bool {
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    let Some(path) = env::var_os("EXACT_CORE_LINKS").map(PathBuf::from) else {
        return true;
    };
    println!("cargo:rerun-if-changed={}", path.display());
    fs::read_to_string(path)
        .expect("read the generated core links")
        .contains(product::code_links::FAMILY_HEADINGS)
}

fn enabled(name: &str) -> bool {
    env::var_os(format!("CARGO_CFG_EXACT_{}", name.to_ascii_uppercase())).is_some()
}

fn main() {
    product::marked(
        "exact_pointer_capture",
        product::code_links::POINTER_CAPTURE,
    );
    println!("cargo:rustc-check-cfg=cfg(exact_platform_paint)");
    if cfg!(feature = "desktop-capture") {
        println!("cargo:rustc-cfg=exact_canvas_capture");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_box_transforms)");
    product::marked("exact_servers", product::code_links::WITH_SERVERS);
    product::marked("exact_native_slots", product::code_links::NATIVE_SLOTS);
    product::marked("exact_theme_modes", product::code_links::THEME_MODES);
    println!("cargo:rustc-check-cfg=cfg(exact_destructive_button)");
    println!("cargo:rustc-check-cfg=cfg(exact_split_detail_bar)");
    println!("cargo:rustc-check-cfg=cfg(exact_header_default)");
    println!("cargo:rustc-check-cfg=cfg(exact_bar_priority)");
    println!("cargo:rustc-check-cfg=cfg(exact_bar_groups)");
    println!("cargo:rustc-check-cfg=cfg(exact_bar_customization)");
    println!("cargo:rustc-check-cfg=cfg(exact_bar_placement)");
    println!("cargo:rustc-check-cfg=cfg(exact_bar_axis)");
    println!("cargo:rustc-check-cfg=cfg(exact_back_display)");
    println!("cargo:rustc-check-cfg=cfg(exact_tab_placement)");
    println!("cargo:rustc-check-cfg=cfg(exact_tab_customization)");
    println!("cargo:rustc-check-cfg=cfg(exact_compact_tabs)");
    println!("cargo:rustc-check-cfg=cfg(exact_sidebar_content)");
    println!("cargo:rustc-check-cfg=cfg(exact_custom_sidebar)");
    println!("cargo:rustc-check-cfg=cfg(exact_title_editor)");
    println!("cargo:rustc-check-cfg=cfg(exact_title_segments)");
    println!("cargo:rustc-check-cfg=cfg(exact_title_group)");
    println!("cargo:rustc-check-cfg=cfg(exact_sheet_stops)");
    println!("cargo:rustc-check-cfg=cfg(exact_modal_blur)");
    println!("cargo:rustc-check-cfg=cfg(exact_field_decorations)");
    println!("cargo:rustc-check-cfg=cfg(exact_inline_cancel)");
    println!("cargo:rustc-check-cfg=cfg(exact_number_field)");
    println!("cargo:rustc-check-cfg=cfg(exact_access_sets)");
    println!("cargo:rustc-check-cfg=cfg(exact_inline_atoms)");
    println!("cargo:rustc-check-cfg=cfg(exact_atom_press)");
    println!("cargo:rustc-check-cfg=cfg(exact_pinch)");
    println!("cargo:rustc-check-cfg=cfg(exact_positions)");
    println!("cargo:rustc-check-cfg=cfg(exact_later_rows)");
    println!("cargo:rustc-check-cfg=cfg(exact_layout_pan)");
    println!("cargo:rustc-check-cfg=cfg(exact_invokers)");
    println!("cargo:rustc-check-cfg=cfg(exact_popover_side)");
    println!("cargo:rustc-check-cfg=cfg(exact_font_smoothing)");
    println!("cargo:rustc-check-cfg=cfg(exact_popover_anchor)");
    println!("cargo:rustc-check-cfg=cfg(exact_popover_rect)");
    println!("cargo:rustc-check-cfg=cfg(exact_dialog_backdrop)");
    println!("cargo:rustc-check-cfg=cfg(exact_full_size_sheets)");
    println!("cargo:rustc-check-cfg=cfg(exact_page_keyframes)");
    println!("cargo:rustc-check-cfg=cfg(exact_apple_backdrop)");
    println!("cargo:rustc-check-cfg=cfg(exact_backdrop_colour)");
    println!("cargo:rustc-check-cfg=cfg(exact_background_layers)");
    println!("cargo:rustc-check-cfg=cfg(exact_interest)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_canvas)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_frame_forms)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_frames)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_open_url)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_pointer_facts)");
    println!("cargo:rustc-check-cfg=cfg(exact_popovers)");
    println!("cargo:rustc-check-cfg=cfg(exact_selection_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_access_focus)");
    println!("cargo:rustc-check-cfg=cfg(exact_file_error)");
    println!("cargo:rustc-check-cfg=cfg(exact_file_folders)");
    println!("cargo:rustc-check-cfg=cfg(exact_file_photos)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_file_drops)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_file_drops)");
    println!("cargo:rustc-check-cfg=cfg(exact_link_drags)");
    println!("cargo:rustc-check-cfg=cfg(exact_drag_results)");
    if enabled("NATIVE") && enabled("CORE_DYNAMIC") {
        println!("cargo:rustc-cfg=exact_link_drags");
        println!("cargo:rustc-cfg=exact_drag_results");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_paste)");
    println!("cargo:rustc-check-cfg=cfg(exact_paste_html)");
    println!("cargo:rustc-check-cfg=cfg(exact_paste_items)");
    println!("cargo:rustc-check-cfg=cfg(exact_composition)");
    println!("cargo:rustc-check-cfg=cfg(exact_audio_reports)");
    println!("cargo:rustc-check-cfg=cfg(exact_audio_level)");
    println!("cargo:rustc-check-cfg=cfg(exact_media_seek)");
    println!("cargo:rustc-check-cfg=cfg(exact_canvas_capture)");
    println!("cargo:rustc-check-cfg=cfg(exact_show_file)");
    println!("cargo:rustc-check-cfg=cfg(exact_apple_motion)");
    println!("cargo:rustc-check-cfg=cfg(exact_motion_transaction)");
    println!("cargo:rustc-check-cfg=cfg(exact_motion_results)");
    if env::var_os("CARGO_FEATURE_MOTION_RESULTS").is_some() {
        println!("cargo:rustc-cfg=exact_motion_results");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_video_cuts)");
    println!("cargo:rustc-check-cfg=cfg(exact_video_start)");
    println!("cargo:rustc-check-cfg=cfg(exact_video_alpha)");
    println!("cargo:rustc-check-cfg=cfg(exact_video_poster)");
    println!("cargo:rustc-check-cfg=cfg(exact_video_picture)");
    println!("cargo:rustc-check-cfg=cfg(exact_frame_counts)");
    println!("cargo:rustc-check-cfg=cfg(exact_video_part)");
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
    println!("cargo:rustc-check-cfg=cfg(exact_android_slider)");
    println!("cargo:rustc-check-cfg=cfg(exact_slider_text)");
    println!("cargo:rustc-check-cfg=cfg(exact_dynamic_slider_text)");
    println!("cargo:rustc-check-cfg=cfg(exact_own_spinbutton)");
    println!("cargo:rustc-check-cfg=cfg(exact_slider_neutral)");
    println!("cargo:rustc-check-cfg=cfg(exact_select_push)");
    println!("cargo:rustc-check-cfg=cfg(exact_slider_thumbless)");
    println!("cargo:rustc-check-cfg=cfg(exact_select_wheel)");
    println!("cargo:rustc-check-cfg=cfg(exact_multiple_dates)");
    println!("cargo:rustc-check-cfg=cfg(exact_search_tokens)");
    println!("cargo:rustc-check-cfg=cfg(exact_slider_limits)");
    println!("cargo:rustc-check-cfg=cfg(exact_keyboard_context)");
    println!("cargo:rustc-check-cfg=cfg(exact_glass_unions)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_rotors)");
    println!("cargo:rustc-check-cfg=cfg(exact_window_rotors)");
    println!("cargo:rustc-check-cfg=cfg(exact_suggestions)");
    println!("cargo:rustc-check-cfg=cfg(exact_geometry_observers)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_selection)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_primary)");
    println!("cargo:rustc-check-cfg=cfg(exact_list_text)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_type_select)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_alert_quit)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_first_click)");
    println!("cargo:rustc-check-cfg=cfg(exact_choice_keys)");
    println!("cargo:rustc-check-cfg=cfg(exact_control_focus)");
    println!("cargo:rustc-check-cfg=cfg(exact_control_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_key_groups)");
    println!("cargo:rustc-check-cfg=cfg(exact_focus_groups)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_swipes)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_before_unload)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_relaunch)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_text_export)");
    println!("cargo:rustc-check-cfg=cfg(exact_document_commands)");
    println!("cargo:rustc-check-cfg=cfg(exact_copy_image)");
    println!("cargo:rustc-check-cfg=cfg(exact_share_html)");
    println!("cargo:rustc-check-cfg=cfg(exact_share_preview)");
    println!("cargo:rustc-check-cfg=cfg(exact_share_files)");
    println!("cargo:rustc-check-cfg=cfg(exact_show_picker)");
    println!("cargo:rustc-check-cfg=cfg(exact_no_shared_streams)");
    println!("cargo:rustc-check-cfg=cfg(exact_no_lossless_changes)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_focus)");
    println!("cargo:rustc-check-cfg=cfg(exact_focus_pairs)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_characters)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_links)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_fetch)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_edges)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_lost)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_selection)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_place)");
    println!("cargo:rustc-check-cfg=cfg(exact_literal_timers)");
    println!("cargo:rustc-check-cfg=cfg(exact_markdown_labels)");
    println!("cargo:rustc-check-cfg=cfg(exact_sdui)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_language)");
    println!("cargo:rustc-check-cfg=cfg(exact_scroll_clip)");
    println!("cargo:rustc-check-cfg=cfg(exact_pointer_titles)");
    println!("cargo:rustc-check-cfg=cfg(exact_hover_look)");
    println!("cargo:rustc-check-cfg=cfg(exact_focus_look)");
    println!("cargo:rustc-check-cfg=cfg(exact_scroll_zoom)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_sidebar_sections)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_combobox)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_meter)");
    println!("cargo:rustc-check-cfg=cfg(exact_inset_clip)");
    println!("cargo:rustc-check-cfg=cfg(exact_shared_labels)");
    println!("cargo:rustc-check-cfg=cfg(exact_route_motion)");
    println!("cargo:rustc-check-cfg=cfg(exact_box_edges)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_size_limit)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_line_ink)");
    println!("cargo:rustc-check-cfg=cfg(exact_image_fade)");
    println!("cargo:rustc-check-cfg=cfg(exact_back_fence_active)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_root)");
    println!("cargo:rustc-check-cfg=cfg(exact_dynamic_host)");
    println!("cargo:rustc-check-cfg=cfg(exact_engine_development)");
    println!("cargo:rustc-check-cfg=cfg(exact_phone_saves)");
    product::selected("../../plan");
    product::marked("exact_confirm_leave", product::code_links::CONFIRM_LEAVE);
    product::marked("exact_visit_visible", product::code_links::VISIT_VISIBLE);
    product::fixed_boxes();
    product::marked("exact_numerals", product::code_links::NUMERALS);
    product::marked("exact_view_timelines", product::code_links::VIEW_TIMELINES);
    product::marked("exact_vertical_text", ".with_vertical_text()");
    product::marked("exact_accent_roles", product::code_links::ACCENT_ROLES);
    product::marked("exact_bottom_bar", product::code_links::BOTTOM_BAR);
    product::marked("exact_translate_math", product::code_links::TRANSLATE_MATH);
    println!("cargo:rustc-check-cfg=cfg(exact_family_headings)");
    if family_headings() {
        println!("cargo:rustc-cfg=exact_family_headings");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_dialogs)");
    println!("cargo:rustc-check-cfg=cfg(exact_canvas_pans)");
    println!("cargo:rustc-check-cfg=cfg(exact_scroll_drags)");
    println!("cargo:rustc-check-cfg=cfg(exact_snap_changes)");
    println!("cargo:rustc-check-cfg=cfg(exact_load_sizes)");
    println!("cargo:rustc-check-cfg=cfg(exact_image_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_hover_pointer)");
    println!("cargo:rustc-check-cfg=cfg(exact_pointer_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_pointer_samples)");
    println!("cargo:rustc-check-cfg=cfg(exact_touch_facts)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_image_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_dispatch_receipt)");
    let no_std = enabled("CORE_NO_STD");
    let product = enabled("CORE_PRODUCT");
    let development = env::var_os("CARGO_FEATURE_DEVELOPMENT").is_some();
    let general = !no_std && !product;
    println!("cargo:rustc-check-cfg=cfg(exact_lazy_keys)");
    // Native key routes already classify the actions when the plan opens.
    let routed = enabled("HOST_APPKIT") || enabled("KEY_ROUTES");
    if !no_std && (!product || routed) && !(routed && enabled("NATIVE")) {
        println!("cargo:rustc-cfg=exact_lazy_keys");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_world_models)");
    if general || enabled("WORLD_MODELS") {
        println!("cargo:rustc-cfg=exact_world_models");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_world_motion)");
    if general || enabled("APPLE_WORLD") || enabled("ANDROID_WORLD") {
        println!("cargo:rustc-cfg=exact_world_motion");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_live_streams)");
    let streams = development || env::var_os("CARGO_FEATURE_EVENT_STREAMS").is_some();
    if (general && streams) || enabled("EVENT_STREAMS") {
        println!("cargo:rustc-cfg=exact_live_streams");
    }
    if general && env::var_os("CARGO_FEATURE_SOCKET_STREAMS").is_some() {
        println!("cargo:rustc-cfg=exact_socket_streams");
    }
    if general && env::var_os("CARGO_FEATURE_SHOW_PICKER").is_some() {
        println!("cargo:rustc-cfg=exact_show_picker");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_names_issuers)");
    let names_issuers =
        !no_std && (development || enabled("IOS_DEVELOPMENT") || enabled("CORE_DEVELOPMENT"));
    if names_issuers {
        println!("cargo:rustc-cfg=exact_names_issuers");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_drawing_limits)");
    if enabled("VECTORS")
        && (!product || enabled("BOUND_PATH"))
        && (names_issuers || enabled("NAMES_ISSUERS") || enabled("ANDROID_DIAGNOSTICS"))
    {
        println!("cargo:rustc-cfg=exact_drawing_limits");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_markdown_runs)");
    println!("cargo:rustc-check-cfg=cfg(exact_no_markdown)");
    if enabled("APPLE_MARKDOWN") {
        println!("cargo:rustc-cfg=exact_markdown_labels");
    }
    if enabled("APPLE_MARKDOWN") || enabled("MARKDOWN_LABELS") || (general && enabled("TIER2_TEXT"))
    {
        println!("cargo:rustc-cfg=exact_markdown_runs");
    }
    let uikit = enabled("NATIVE") && env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios");
    if !product || enabled("CORE_DYNAMIC") {
        // UIKit selects the reader in the app archive or the reloadable host.
        if !uikit && env::var_os("EXACT_ORIGIN_CODE").is_none() {
            println!("cargo:rustc-cfg=exact_layout_pan");
        }
        println!("cargo:rustc-cfg=exact_invokers");
        if enabled("NATIVE") && !enabled("HOST_APPKIT") {
            println!("cargo:rustc-cfg=exact_dynamic_slider_text");
        }
    }
    // Origin cannot receive copies of pasted or dropped files.
    println!("cargo:rerun-if-env-changed=EXACT_ORIGIN_CODE");
    println!("cargo:rustc-check-cfg=cfg(exact_route_flights)");
    if (uikit && enabled("SHARED_ELEMENTS"))
        || (!product && !enabled("ANDROID_CANVAS") && !enabled("HOST_APPKIT"))
    {
        println!("cargo:rustc-cfg=exact_route_flights");
    }
    if (enabled("HOST_APPKIT") || uikit)
        && (!product || enabled("CORE_DYNAMIC"))
        && env::var_os("EXACT_ORIGIN_CODE").is_none()
    {
        if enabled("HOST_APPKIT") {
            println!("cargo:rustc-cfg=exact_mac_file_drops");
        }
        println!("cargo:rustc-cfg=exact_paste");
        println!("cargo:rustc-cfg=exact_paste_html");
        println!("cargo:rustc-cfg=exact_paste_items");
    }
    if general {
        if enabled("NATIVE") && !uikit && !enabled("NO_SCENE_COLOURS") {
            println!("cargo:rustc-cfg=exact_slider_limits");
            println!("cargo:rustc-cfg=exact_keyboard_context");
            println!("cargo:rustc-cfg=exact_list_rotors");
            // The plan reader leaves this out of the shared Android engine too.
            if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
                println!("cargo:rustc-cfg=exact_window_rotors");
            }
            println!("cargo:rustc-cfg=exact_suggestions");
        }
        println!("cargo:rustc-cfg=exact_dynamic_host");
        if enabled("HOST_APPKIT") && enabled("NATIVE") {
            println!("cargo:rustc-cfg=exact_reader_links");
            println!("cargo:rustc-cfg=exact_reader_fetch");
            println!("cargo:rustc-cfg=exact_reader_edges");
            println!("cargo:rustc-cfg=exact_reader_lost");
            println!("cargo:rustc-cfg=exact_reader_place");
        }
        if development {
            println!("cargo:rustc-cfg=exact_engine_development");
        }
        // The general native engine accepts every plan. Release archives select their handlers.
        if enabled("NATIVE") {
            println!("cargo:rustc-cfg=exact_selection_events");
            println!("cargo:rustc-cfg=exact_reader_selection");
            println!("cargo:rustc-cfg=exact_scroll_drags");
            println!("cargo:rustc-cfg=exact_snap_changes");
            println!("cargo:rustc-cfg=exact_load_sizes");
            println!("cargo:rustc-cfg=exact_pinch");
        }
    }
    let dynamic_canvas = general && enabled("ANDROID_CANVAS");
    if dynamic_canvas {
        println!("cargo:rustc-cfg=exact_canvas_pans");
    }
    if dynamic_canvas && enabled("NATIVE") {
        println!("cargo:rustc-cfg=exact_pointer_events");
    }
    if dynamic_canvas && enabled("CANVAS_IMAGES") && enabled("NATIVE") {
        println!("cargo:rustc-cfg=exact_android_image_events");
    }
    let back = enabled("BACK_FENCE") || enabled("DIALOGS");
    if !no_std && back {
        println!("cargo:rustc-cfg=exact_back_fence_active");
    }
    if !no_std
        && (back || dynamic_canvas || enabled("CANVAS_PANS") || enabled("ANDROID_IMAGE_EVENTS"))
    {
        println!("cargo:rustc-cfg=exact_dispatch_receipt");
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(output.join("sides_visit.rs"), sides_visit()).unwrap();
}

fn sides_visit() -> String {
    let catalogue = "../../scene/tables/scene.json";
    println!("cargo:rerun-if-changed={catalogue}");
    let table: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(catalogue).unwrap()).unwrap();
    let (mut fields, mut sparse, mut visits) = (String::new(), String::new(), String::new());
    for t in table["tables"].as_array().unwrap() {
        let (Some(rows), Some(name)) = (t["rows"].as_str(), t["name"].as_str()) else {
            continue;
        };
        if rows == "nodes" {
            continue;
        }
        let cfg = if t["sparse_extension"] == true {
            match t["feature"].as_str() {
                None => "#[cfg(not(any(target_os = \"ios\", exact_no_scene_colours)))] ".into(),
                Some("native") if name == "SliderLimits" => "#[cfg(all(exact_native, any(exact_slider_limits, not(any(target_os = \"ios\", exact_no_scene_colours)))))] ".into(),
                Some("native") if name == "KeyboardContext" => "#[cfg(all(exact_native, any(exact_keyboard_context, not(any(target_os = \"ios\", exact_no_scene_colours)))))] ".into(),
                Some("native") if name == "ListRotor" => "#[cfg(all(exact_native, any(exact_list_rotors, not(any(target_os = \"ios\", exact_no_scene_colours)))))] ".into(),
                Some("native") if name == "Suggestion" => "#[cfg(all(exact_native, any(exact_suggestions, not(any(target_os = \"ios\", exact_no_scene_colours)))))] ".into(),
                Some("inset_clip") => "#[cfg(exact_inset_clip)] ".into(),
                Some("backdrop_colour") => "#[cfg(exact_backdrop_colour)] ".into(),
                Some("platform_paint") => "#[cfg(exact_platform_paint)] ".into(),
                Some("shared_labels") => "#[cfg(exact_shared_labels)] ".into(),
                Some("glass_unions") => "#[cfg(exact_glass_unions)] ".into(),
                Some("route_motion") => "#[cfg(exact_route_motion)] ".into(),
                Some("mac_combobox") => "#[cfg(any(exact_mac_combobox, exact_choice_keys))] ".into(),
                Some("focus_look") => "#[cfg(exact_focus_look)] ".into(),
                Some("box_edges") => "#[cfg(exact_box_edges)] ".into(),
                Some("sdui") => {
                    "#[cfg(all(not(any(target_os = \"ios\", exact_no_scene_colours)), any(not(target_os = \"android\"), exact_sdui)))] ".into()
                }
                Some(named @ ("text_language" | "scroll_clip" | "hover_look" | "scroll_zoom" | "text_size_limit" | "text_line_ink" | "image_fade" | "mac_meter")) => format!(
                    "#[cfg(any(exact_{named}, not(any(target_os = \"android\", target_os = \"ios\", exact_no_scene_colours))))] "
                ),
                Some(other) => panic!("map the sparse scene feature {other} to its selection"),
            }
        } else {
            match t["feature"].as_str() {
                None => String::new(),
                Some("images") => "#[cfg(exact_canvas_images)] ".into(),
                Some("native") if t["standalone"].as_str().is_some_and(enabled) => String::new(),
                Some("native") => "#[cfg(exact_native)] ".into(),
                Some("admission") => "#[cfg(exact_scene_admission)] ".into(),
                Some("vectors") => "#[cfg(exact_vectors)] ".into(),
                Some("sdui") => "#[cfg(any(not(target_os = \"android\"), exact_sdui))] ".into(),
                Some("tier2_text") => "#[cfg(exact_tier2_text)] ".into(),
                Some("audio") => "#[cfg(exact_audio)] ".into(),
                Some("field_decorations") => "#[cfg(exact_field_decorations)] ".into(),
                Some("hatches") => "#[cfg(exact_hatches)] ".into(),
                Some("access_sets") => "#[cfg(exact_access_sets)] ".into(),
                Some(other) => panic!("map the scene feature {other} to its selection"),
            }
        };
        let held = match t["sparse_extension"] == true {
            true => &mut sparse,
            false => &mut fields,
        };
        *held += &format!("{cfg}{rows},\n");
        visits += &format!("{cfg}add::<exact_scene::{name}>(scene, identities, {rows});\n");
    }
    let any =
        "#[cfg(any(all(exact_native, any(exact_slider_limits, exact_suggestions, exact_keyboard_context, exact_list_rotors)), exact_text_language, exact_scroll_clip, exact_hover_look, exact_focus_look, exact_scroll_zoom, exact_text_size_limit, exact_text_line_ink, exact_image_fade, exact_backdrop_colour, exact_platform_paint, exact_shared_labels, exact_route_motion, exact_glass_unions, exact_box_edges, exact_mac_meter, exact_mac_combobox, exact_choice_keys, exact_inset_clip, not(any(target_os = \"ios\", exact_no_scene_colours))))] ";
    let destructure = format!(
        "let exact_scene::Sides {{\n{fields}{any}sparse,\n}} = sides;\n\
         {any}let exact_scene::SparseSides {{\n{sparse}}} = sparse.take();\n"
    );
    format!("{{\n{destructure}{visits}}}\n")
}
