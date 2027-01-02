//! The Cargo command that builds a core product's session archive, and the archive it writes.
use super::core_product::Selected;
use super::*;
use std::process::Command;

/// Map a supported core product piece to its Cargo package and library target name.
fn package_for(piece: &str) -> Option<(&'static str, &'static str)> {
    match piece {
        "session" => Some(("exact-apple-session", "exact_apple_session")),
        "transport" => Some(("exact-apple-transport", "exact_apple_transport")),
        "shown" => Some(("exact-apple-shown", "exact_apple_shown")),
        "inputs" => Some(("exact-apple-inputs", "exact_apple_inputs")),
        _ => None,
    }
}

/// Core products support the session, transport, shown, and inputs archives of the
/// base, typography, native, admission, and vector catalogues, in both release and development builds.
pub(super) fn admit(
    _development: bool,
    catalogue: &str,
    piece: &str,
) -> Result<(&'static str, &'static str)> {
    let base = catalogue.strip_suffix("-images").unwrap_or(catalogue);
    let family = base
        .strip_prefix("rust-vectors")
        .or_else(|| base.strip_prefix("rust"));
    let supported = matches!(family, Some("" | "-typography" | "-native" | "-admission"));
    package_for(piece).filter(|_| supported).ok_or_else(|| {
        Failure::finding(
            format!(
                "a core product's session has no {piece} archive of the {catalogue} catalogue; build this product on the current engine"
            ),
            &build_fix("device"),
        )
    })
}

/// The directory, under a product's own, that its session archive is built in, and the
/// cfg that selects the core in it. The catalogue shares the cfg for fixed text.
pub(super) const DIRECTORY: &str = "rust-core";
const DIRECTORY_TIER2: &str = "rust-core-tier2";
const DYNAMIC_DIRECTORY: &str = "rust-core-dynamic";
const REMAP: [&str; 2] = [
    "--remap-path-prefix=.=exact3",
    "--remap-path-prefix=/rustc/=/rustc/",
];
pub(super) const SELECTS: &str = "exact_core_product";
pub(super) const DYNAMIC: &str = "exact_core_dynamic";
pub(super) const NO_STD: &str = "exact_core_no_std";
const SHARED_SETTINGS: &str = "exact_shared_settings";
pub(super) const TIER2_TEXT: &str = "exact_tier2_text";

fn core_archive_args(directory: &str, target: &str, piece: &str) -> Vec<String> {
    let (package, _) = package_for(piece).expect("admitted core product piece");
    let mut args = strings(&[
        "rustc",
        "--locked",
        "--offline",
        "--message-format=json-render-diagnostics",
    ]);
    args.extend(staticlib_args(target, directory, package));
    args
}

fn recipe_for_plan(directory: &str, plan: &CoreArchivePlan, links: Option<&str>) -> Vec<String> {
    let target = &plan.target;
    let piece = plan.piece.as_str();
    let query = plan.queries.is_some();
    let mut args = if query {
        queries::archive_args(target, directory)
    } else {
        core_archive_args(directory, target, piece)
    };
    let text = if plan.uniform {
        "uniform-text"
    } else if plan.tier2_stress_lab {
        "tier2-stress-lab"
    } else {
        "tier2-text"
    };
    let actor = !plan.data_actor.is_empty();
    let streams = !plan.event_streams.is_empty();
    let modules = plan.app_modules || plan.app_services.packages;
    let mut features = selected([
        (plan.tier2, text),
        (plan.gestures, "gestures"),
        (modules, "app-modules"),
        (
            !modules && (plan.app_module_views || plan.app_services.streams),
            "app-module-views",
        ),
        (actor, "data-actor"),
        (plan.script_streams, "script-streams"),
        (plan.ibex_carrier && !actor, "ibex-carrier"),
        (plan.clipboard_writer, "clipboard-writer"),
        // The writer has the sanitizer too.
        (
            plan.clipboard_html && !plan.clipboard_writer,
            "clipboard-html",
        ),
        (streams, "event-streams"),
    ])
    .map(|name| {
        // The captured archive exports its own clipboard entry.
        let captured = name == "clipboard-writer" && matches!(piece, "inputs" | "shown");
        match (query, captured) {
            (true, true) => format!("exact-apple-{piece}/{name}"),
            (false, true) => name.to_owned(),
            (false, false) if piece == "session" => name.to_owned(),
            _ => format!("exact-apple-session/{name}"),
        }
    })
    .collect::<Vec<_>>();
    let force = |args: &mut Vec<String>, name: &str, value: &str| {
        args.extend([
            "--config".into(),
            format!("env.{name}.value={value:?}"),
            "--config".into(),
            format!("env.{name}.force=true"),
        ]);
    };
    if actor {
        force(&mut args, "EXACT_DATA_ACTOR", &plan.data_actor.join("\n"));
    }
    if streams {
        force(&mut args, "EXACT_EVENT_STREAMS", &plan.event_streams);
    }
    // The worker is in these archives.
    let worker = [
        (plan.worker_haptics, "worker-haptics"),
        (
            plan.uniform && matches!(piece, "inputs" | "shown"),
            "uniform",
        ),
    ];
    features.extend(selected(worker).map(|name| match query {
        true => format!("exact-apple-{piece}/{name}"),
        false => name.to_owned(),
    }));
    if !features.is_empty() {
        args.extend(["--features".into(), features.join(",")]);
    }
    if !query && plan.product(links.is_some()) {
        args.push("--config".into());
        args.push("profile.release.panic=\"abort\"".into());
    }
    if !plan.development && plan.uikit.large_binding_table && links.is_some() {
        args.extend(strings(&[
            "--config",
            "profile.release.package.exact-plan.opt-level=3",
        ]));
    }
    if let Some(links) = links {
        force(&mut args, "EXACT_CORE_LINKS", links);
    }
    let linkage = links.map_or(Linkage::Shared, |_| Linkage::Generated);
    push_rustflags(&mut args, &rustflags(plan, linkage));
    // Cargo compiles the app's own library apart, and rustc refuses two builds of `std` in one link.
    if plan.mac_store_package.is_none() {
        push_own_std(&mut args, target, plan.development);
    }
    args
}

#[derive(Clone, Copy, PartialEq)]
enum Linkage {
    Shared,
    Generated,
    AppOwned,
}

fn rustflags(plan: &CoreArchivePlan, linkage: Linkage) -> Vec<&'static str> {
    let mut flags = Vec::new();
    let embedded = linkage == Linkage::AppOwned;
    let linked = linkage == Linkage::Generated;
    let product = !embedded && plan.product(linked);
    let can_change = plan.development || embedded;
    let counter = plan.frame_counts && !plan.appkit_host;
    if product {
        flags.extend(REMAP);
    }
    catalogue_flags(&mut flags, &plan.catalogue, plan.images);
    // AppKit module packs need these callbacks even without a per-plan links file.
    flags.extend(plan.app_services.cfgs().flat_map(|name| ["--cfg", name]));
    flags.extend(cfgs([
        (
            plan.ibex_carrier && plan.uikit.delivery_check,
            "exact_update_script",
        ),
        (
            plan.uikit.delivery_check || (plan.mac_updates && plan.mac_delivery_check),
            "exact_delivery_check",
        ),
        (plan.uikit.simulator_saves, "exact_phone_saves"),
        (plan.uikit.phone_revisions, "exact_phone_revisions"),
        (plan.app_code, "exact_app_library"),
        (plan.app_direct, "exact_app_direct"),
        (plan.app_http, "exact_app_http"),
        (plan.module_emissions, "exact_module_emissions"),
        (plan.uikit.push_wakes, "exact_push_wakes"),
        (plan.app_upload, "exact_app_upload"),
        (plan.app_download, "exact_app_download"),
        (plan.app_socket, "exact_app_socket"),
        (plan.app_secrets, "exact_app_secrets"),
        (plan.worlds, "exact_apple_world"),
        (plan.world_models, "exact_world_models"),
        (plan.canvas_capture, "exact_canvas_capture"),
        (
            // A stream of compiled app code stays open as an iterator of `app.ts` does.
            !plan.data_actor.is_empty() || plan.app_services.streams || plan.script_streams,
            "exact_data_actor",
        ),
        (!plan.event_streams.is_empty(), "exact_event_streams"),
        (
            super::streams::sockets(&plan.event_streams),
            "exact_socket_streams",
        ),
        (plan.tier2, TIER2_TEXT),
        (plan.control_label, "exact_control_label"),
        (plan.switch_control, "exact_switch_control"),
        (
            !(plan.system_spacing || can_change),
            super::NO_SYSTEM_SPACING,
        ),
        (
            plan.app_modules && !(plan.shared_streams || can_change),
            "exact_no_shared_streams",
        ),
        (
            plan.app_modules && !(plan.lossless_changes || plan.app_services.streams || can_change),
            "exact_no_lossless_changes",
        ),
        (plan.date_picker, "exact_date_input"),
        (plan.uikit.multiple_dates, "exact_multiple_dates"),
        (plan.color_well, "exact_color_input"),
        (plan.live_options, "exact_live_options"),
        (plan.uikit.grouped_rows, "exact_grouped_rows"),
        (plan.uikit.grouped_labels, "exact_grouped_labels"),
        (plan.uikit.section_reorder, "exact_section_reorder"),
        (
            plan.root_settings || plan.uikit.watch_state,
            "exact_root_settings",
        ),
        (plan.forget, "exact_forget"),
        (plan.uikit.watch_state, "exact_watch_state"),
        (plan.restoration_state, "exact_restoration_state"),
        (plan.kept_mutations, "exact_kept_mutations"),
        (
            plan.kept_mutations && !plan.development,
            "exact_kept_release",
        ),
        (plan.uikit.app_intents, "exact_app_intents"),
        (plan.glass_availability, "exact_glass_availability"),
        (plan.screen_turn, "exact_screen_turn"),
        (plan.wall_clock, "exact_wall_clock"),
        (plan.uikit.page || counter, "exact_page"),
        (counter, "exact_frame_counts"),
        (plan.uikit.scene_capture, "exact_scene_capture"),
        (plan.uikit.activities, "exact_activities"),
    ]));
    if product || embedded {
        // The scene reader and writer need the same controls even when the app
        // supplies its own Rust session. Only a generated product may trim it.
        let fixed = !(plan.uikit.delivery_check || can_change || plan.appkit_host);
        flags.extend(cfgs([
            (product, SELECTS),
            (
                fixed && plan.uikit.image_events && !flags.contains(&"exact_native"),
                "exact_image_events",
            ),
            (plan.uikit.shortcut_rows, "exact_shortcuts"),
            (plan.uikit.hatches, "exact_hatches"),
            (plan.field_decorations, "exact_field_decorations"),
            (plan.playback.audio, "exact_audio"),
            (product && plan.text_root, "exact_text_root"),
            (
                plan.uikit.positions
                    && !plan.appkit_host
                    && !plan.development
                    && flags.contains(&"exact_native"),
                "exact_positions",
            ),
            (
                plan.uikit.later_rows
                    && !plan.appkit_host
                    && !plan.development
                    && flags.contains(&"exact_native"),
                "exact_later_rows",
            ),
            (plan.uikit.bundled_plan, "exact_bundled_plan"),
            (plan.mac_updates, "exact_check_update"),
            (fixed && !plan.markdown_runs, "exact_no_markdown"),
            (fixed && !plan.uikit.section_rows, "exact_no_section_rows"),
            (product && !plan.timer_delays, "exact_literal_timers"),
            (plan.uikit.button_metrics, "exact_button_metrics"),
            (plan.uikit.date_metrics, "exact_date_metrics"),
            (plan.uikit.checkbox, "exact_checkbox_control"),
            (plan.uikit.sheet_return, "exact_sheet_return"),
            (plan.uikit.sheet_stops, "exact_sheet_stops"),
            (plan.uikit.modal_blur, "exact_modal_blur"),
            (plan.uikit.key_routes, "exact_key_routes"),
            (plan.uikit.pointer_events, "exact_pointer_events"),
            (plan.uikit.pointer_samples, "exact_pointer_samples"),
            (plan.uikit.touch_facts, "exact_touch_facts"),
            (plan.uikit.context_events, "exact_context_events"),
            (plan.uikit.bar_menus, "exact_bar_menus"),
            (plan.uikit.split_detail_bar, "exact_split_detail_bar"),
            (plan.uikit.leading_titles, "exact_leading_titles"),
            (plan.header_default, "exact_header_default"),
            (plan.bar_priority, "exact_bar_priority"),
            (plan.bar_groups, "exact_bar_groups"),
            (plan.bar_placement, "exact_bar_placement"),
            (plan.bar_axis, "exact_bar_axis"),
            (plan.back_display, "exact_back_display"),
            (plan.uikit.tab_placement, "exact_tab_placement"),
            (plan.uikit.tab_customization, "exact_tab_customization"),
            (plan.uikit.sidebar_content, "exact_sidebar_content"),
            (plan.uikit.compact_tabs, "exact_compact_tabs"),
            (plan.uikit.bar_customization, "exact_bar_customization"),
            (plan.uikit.title_editor, "exact_title_editor"),
            (plan.title_segments, "exact_title_segments"),
            (plan.uikit.title_group, "exact_title_group"),
            (plan.uikit.shared_elements, "exact_shared_elements"),
            (plan.invokers, "exact_invokers"),
            (plan.uikit.arrangement, "exact_arrangement"),
            (plan.file_picker, "exact_file_input"),
            (plan.file_folders, "exact_file_folders"),
            (plan.file_photos, "exact_file_photos"),
            (plan.file_cancel, "exact_file_cancel"),
            (plan.file_error, "exact_file_error"),
            (plan.slider_text, "exact_slider_text"),
            (plan.slider_neutral, "exact_slider_neutral"),
            (plan.select_push, "exact_select_push"),
            (plan.uikit.slider_thumbless, "exact_slider_thumbless"),
            (plan.uikit.select_wheel, "exact_select_wheel"),
            (plan.bound_path, "exact_bound_path"),
            (plan.uikit.vector_clips, "exact_vector_clips"),
            (plan.uikit.vector_gradients, "exact_vector_gradients"),
            (plan.field_length, "exact_field_length"),
            (plan.field_graphemes, "exact_field_graphemes"),
            (plan.editor_find, "exact_editor_find"),
            (plan.hint_size, "exact_apple_hint_size"),
            (plan.hint_choices, "exact_apple_hint_choices"),
            (
                product && (plan.visibility || plan.mac_dynamic(linked)),
                "exact_canvas_visibility",
            ),
            (plan.inline_atoms, "exact_inline_atoms"),
            (plan.atom_press, "exact_atom_press"),
            (plan.uikit.orientationlock, "exact_orientationlock"),
            (plan.playback.audio_level, "exact_audio_level"),
            (
                plan.playback.audio_reports || plan.playback.drives_video(),
                "exact_audio_reports",
            ),
            (plan.playback.video_policy, "exact_video_policy"),
            (plan.playback.video_cuts, "exact_video_cuts"),
            (plan.playback.video_start, "exact_video_start"),
            (plan.playback.poster, "exact_video_poster"),
            (plan.playback.picture, "exact_video_picture"),
            (
                plan.playback.part || plan.playback.audio_part,
                "exact_video_part",
            ),
            (plan.playback.now_playing(), "exact_now_playing"),
            (plan.wakelock, "exact_wakelock"),
            (plan.uikit.brightness, "exact_window_requests"),
            (plan.sounds, "exact_sounds"),
            (product && plan.uses_no_std(), NO_STD),
        ]));
    }
    flags.extend(plan_cfgs(plan));
    flags.extend(host_cfgs(plan, linkage));
    if !embedded {
        flags.extend_from_slice(release_size_flags(&plan.target, plan.development));
    }
    flags
}

/// Cargo's arguments for the stampable `dev-device` dynamic-core archive (LLP 1242 D2.2):
/// isolated in `rust-core-dynamic` with `exact_core_dynamic` so per-app core products never
/// depend on `exact-core-link`, `exact-runner`, or `exact-kernel` (P9).
pub(super) fn ios_dynamic_recipe(
    directory: &str,
    target: &str,
    (catalogue, piece): (&str, &str),
    host: &Selected,
) -> Vec<String> {
    let mut args = core_archive_args(directory, target, piece);
    args.extend(strings(&["--config", "profile.release.panic=\"abort\""]));
    let mut flags = REMAP.to_vec();
    flags.extend(cfgs([
        (true, SELECTS),
        (true, "exact_canvas_visibility"),
        (true, DYNAMIC),
        (host.phone, "exact_phone_saves"),
        (host.config.native_measure, "exact_native_measure"),
        (true, "exact_layout_pan"),
        (true, "exact_pinch"),
        (true, "exact_selection_events"),
        (true, "exact_scroll_drags"),
        (true, "exact_snap_changes"),
        (true, "exact_load_sizes"),
        (host.config.uikit.sheet_return, "exact_sheet_return"),
        (true, "exact_bar_menus"),
        (true, "exact_split_detail_bar"),
        (true, "exact_leading_titles"),
        (true, "exact_header_default"),
        (true, "exact_bar_priority"),
        (true, "exact_bar_groups"),
        (true, "exact_bar_placement"),
        (true, "exact_bar_axis"),
        (true, "exact_back_display"),
        (true, "exact_tab_placement"),
        (true, "exact_tab_customization"),
        (true, "exact_sidebar_content"),
        (true, "exact_compact_tabs"),
        (true, "exact_bar_customization"),
        (true, "exact_title_editor"),
        (true, "exact_title_segments"),
        (true, "exact_title_group"),
        (true, "exact_sheet_stops"),
        (true, "exact_shared_elements"),
        (true, "exact_route_motion"),
        (true, "exact_arrangement"),
        (true, "exact_sizing_titles"),
        (true, "exact_button_subtitles"),
        (true, "exact_date_input"),
        (true, "exact_button_metrics"),
        (true, "exact_date_metrics"),
        (true, "exact_multiple_dates"),
        (true, "exact_color_input"),
        (true, "exact_field_length"),
        (true, "exact_field_graphemes"),
        (true, "exact_editor_find"),
        (true, "exact_apple_hint_size"),
        (true, "exact_apple_hint_choices"),
        (true, "exact_apple_backdrop"),
        (true, "exact_backdrop_colour"),
        (true, "exact_platform_paint"),
        (true, "exact_resource_usage"),
        (true, "exact_glass_availability"),
        (true, "exact_screen_turn"),
        (true, "exact_popover_side"),
        (true, "exact_text_popover"),
        (true, "exact_popovers"),
        (true, "exact_popover_anchor"),
        (true, "exact_popover_rect"),
        (true, "exact_box_transforms"),
        (true, "exact_list_transitions"),
        (true, "exact_background_layers"),
        (true, "exact_shared_labels"),
        (true, "exact_box_edges"),
        (true, "exact_scroll_clip"),
        (true, "exact_hover_look"),
        (true, "exact_focus_look"),
        (true, "exact_scroll_zoom"),
        (true, "exact_image_fade"),
        (true, "exact_pane_choice"),
        (true, "exact_visible_visits"),
        (true, "exact_leave_reply"),
        (true, "exact_wall_clock"),
        (true, "exact_page"),
        (true, "exact_localized"),
        (catalogue.starts_with("rust-vectors"), "exact_bound_path"),
        (catalogue.starts_with("rust-vectors"), "exact_vector_clips"),
        (
            catalogue.starts_with("rust-vectors"),
            "exact_vector_gradients",
        ),
        (true, IOS_DEVELOPMENT),
        (true, "exact_preview_clock"),
        (true, "exact_modal_blur"),
        (true, "exact_copy_image"),
        (true, "exact_share_results"),
        (true, "exact_show_file"),
        (true, "exact_url_results"),
        (true, "exact_share_html"),
        (true, "exact_share_files"),
        (true, "exact_share_preview"),
        (true, "exact_show_picker"),
        (true, "exact_forget"),
        (true, "exact_reveal_results"),
        (true, "exact_restart_session"),
        (true, "exact_motion_results"),
        (true, "exact_motion_transaction"),
        (true, "exact_apple_motion"),
        (true, "exact_text_ranges"),
        (true, "exact_range_frames"),
        (true, "exact_scroll_metrics"),
        (true, "exact_page_scroll"),
        (true, "exact_swipe_toggles"),
        (true, "exact_text_language"),
        (true, "exact_inset_clip"),
        (true, "exact_text_size_limit"),
        (true, "exact_text_line_ink"),
        (true, "exact_key_routes"),
        (true, "exact_hover_pointer"),
        (true, "exact_pointer_events"),
        (true, "exact_pointer_samples"),
        (true, "exact_touch_facts"),
        (true, "exact_context_events"),
        (true, "exact_press_detail"),
        (true, "exact_event_facts"),
        (true, "exact_destructive_button"),
        (true, "exact_advisory"),
        (true, "exact_pointer_titles"),
        (true, "exact_access_options"),
        (true, "exact_list_rotors"),
        (true, "exact_mac_combobox"),
        (true, "exact_glass_unions"),
        (true, "exact_window_rotors"),
        (true, "exact_accessibility_actions"),
        (true, "exact_access_focus"),
        (true, "exact_focus_pairs"),
        (true, "exact_access_disabled"),
        (true, "exact_file_input"),
        (true, "exact_file_folders"),
        (true, "exact_file_photos"),
        (true, "exact_mac_file_drops"),
        (true, "exact_file_cancel"),
        (true, "exact_file_error"),
        (true, "exact_slider_neutral"),
        (true, "exact_select_push"),
        (true, "exact_slider_thumbless"),
        (true, "exact_select_wheel"),
        (true, "exact_slider_limits"),
        (true, "exact_control_focus"),
        (true, "exact_control_events"),
        (true, "exact_choice_keys"),
        (true, "exact_keyboard_context"),
        (true, "exact_suggestions"),
        (true, "exact_composition"),
        (true, "exact_paste"),
        (true, "exact_paste_html"),
        (true, "exact_paste_items"),
        (true, "exact_vertical_input"),
        (true, "exact_keyboard_accessory"),
        (true, "exact_inline_cancel"),
        (true, "exact_number_field"),
        (true, "exact_writing_suggestions"),
        (true, "exact_switch_control"),
        (true, "exact_checkbox_control"),
        (true, "exact_grouped_rows"),
        (true, "exact_grouped_labels"),
        (true, "exact_control_label"),
        (true, "exact_section_reorder"),
        (true, "exact_tile_reorder"),
        (true, "exact_select_control"),
        (true, "exact_search_tokens"),
        (true, "exact_live_options"),
        (true, SHARED_SETTINGS),
        (
            host.config.ibex_carrier && host.config.uikit.delivery_check,
            "exact_update_script",
        ),
        (host.config.uikit.delivery_check, "exact_delivery_check"),
        (true, "exact_update_refusals"),
        (host.config.app_http, "exact_app_http"),
        (host.config.app_upload, "exact_app_upload"),
        (host.config.app_download, "exact_app_download"),
        (host.config.app_secrets, "exact_app_secrets"),
    ]));
    catalogue_flags(&mut flags, catalogue, host.config.images);
    if flags.contains(&"exact_native") {
        flags.extend(["--cfg", "exact_apple_markdown"]);
    }
    push_rustflags(&mut args, &flags);
    let features = if host.module_host {
        "exact-apple-session/gestures,exact-apple-session/app-modules,exact-apple-session/ibex-carrier,clipboard-writer"
    } else {
        "exact-apple-session/gestures,clipboard-writer"
    };
    args.extend(strings(&["--features", features]));
    args
}

pub(super) fn dynamic_archive(
    out: &Path,
    options: Options,
    (catalogue, piece): (&str, &str),
    host: &Selected,
) -> Result<PathBuf> {
    let (_, library) = admit(options.development, catalogue, piece)?;
    let dir = out.join(DYNAMIC_DIRECTORY);
    let target = catalogue::target(options.simulator);
    let mut args = ios_dynamic_recipe(archive_path(&dir)?, target, (catalogue, piece), host);
    push_quick(&mut args, host.quick);
    let cargo = catalogue::device_cargo(&root(), &dir, &mut args)?;
    run_archive(cargo, &args, library)
}

pub(super) fn core_directory(out: &Path, tier2: bool) -> PathBuf {
    out.join(if tier2 { DIRECTORY_TIER2 } else { DIRECTORY })
}

fn archive_path(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| "the core product's output path is not UTF-8".into())
}

pub(super) fn core_links(out: &Path, source: &str) -> Result<String> {
    let path = out.join("core-links.rs");
    // Cargo tracks this include! by timestamp. Keep an unchanged archive fresh.
    if fs::read(&path).as_deref().ok() != Some(source.as_bytes()) {
        fs::write(&path, source)?;
    }
    Ok(archive_path(&path)?.to_owned())
}

/// Archive inputs outside the shared AppKit host. Move a field to
/// `CoreArchivePlan` when AppKit needs to include it in host reuse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UIKitFeatures {
    pub(super) simulator_saves: bool,
    pub(super) phone_revisions: bool,
    pub(super) image_events: bool,
    pub(super) remote_tab_icons: bool,
    pub(super) tab_placement: bool,
    pub(super) tab_customization: bool,
    pub(super) sidebar_content: bool,
    pub(super) compact_tabs: bool,
    pub(super) positions: bool,
    /// A page of the app can have rows far below its port, which follow its first frame.
    pub(super) later_rows: bool,
    pub(super) bundled_plan: bool,
    pub(super) large_binding_table: bool,
    pub(super) delivery_check: bool,
    pub(super) control_focus: bool,
    pub(super) control_events: bool,
    pub(super) keyboard_context: bool,
    pub(super) keyboard_accessory: bool,
    pub(super) inline_cancel: bool,
    pub(super) number_field: bool,
    pub(super) orientationlock: bool,
    pub(super) brightness: bool,
    pub(super) scene_capture: bool,
    pub(super) bar_menus: bool,
    pub(super) bar_customization: bool,
    pub(super) title_editor: bool,
    pub(super) title_group: bool,
    pub(super) split_detail_bar: bool,
    pub(super) leading_titles: bool,
    pub(super) shared_elements: bool,
    pub(super) route_motion: bool,
    pub(super) shortcut_rows: bool,
    pub(super) press_detail: bool,
    pub(super) arrangement: bool,
    pub(super) hatches: bool,
    pub(super) key_routes: bool,
    pub(super) hover_pointer: bool,
    pub(super) pointer_events: bool,
    pub(super) pointer_samples: bool,
    pub(super) touch_facts: bool,
    pub(super) scroll_drag_end: bool,
    pub(super) resource_usage: bool,
    /// A `contextmenu` handler outside the links that open a menu.
    pub(super) context_events: bool,
    pub(super) inset_clip: bool,
    pub(super) vector_clips: bool,
    pub(super) vector_gradients: bool,
    pub(super) grouped_rows: bool,
    pub(super) grouped_labels: bool,
    pub(super) section_reorder: bool,
    pub(super) tile_reorder: bool,
    /// Whether a list windows the rows inside its sections.
    pub(super) section_rows: bool,
    /// The plan reads the scene's visibility or focus, or polls while it is visible.
    pub(super) page: bool,
    /// The plan reads the push-to-start token.
    pub(super) activities: bool,
    pub(super) button_metrics: bool,
    pub(super) date_metrics: bool,
    pub(super) checkbox: bool,
    pub(super) slider_thumbless: bool,
    pub(super) select_wheel: bool,
    pub(super) multiple_dates: bool,
    pub(super) access_focus: bool,
    pub(super) pointer_titles: bool,
    pub(super) sheet_return: bool,
    pub(super) sheet_stops: bool,
    pub(super) modal_blur: bool,
    pub(super) show_file: bool,
    pub(super) watch_state: bool,
    /// The app saves values for its widgets from the displayed session.
    pub widget_values: bool,
    pub(super) app_intents: bool,
    pub(super) push_wakes: bool,
}

/// Shared single-archive Apple Core-product recipe plan (`LLP 1252` D1.2, `P11`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreArchivePlan {
    pub uikit: UIKitFeatures,
    pub target: String,
    pub deployment_target: Option<String>,
    pub development: bool,
    /// The build stays on this machine ([`push_quick`]).
    pub quick: bool,
    pub catalogue: String,
    pub piece: String,
    pub images: bool,
    pub worlds: bool,
    pub world_models: bool,
    pub canvas_capture: bool,
    pub tier2: bool,
    /// Whether the uniform renderer draws the page. The engine then lays text out in its font.
    pub uniform: bool,
    /// Enable the `gestures` Cargo feature alongside `--cfg exact_apple_world` or
    /// `--cfg exact_tier2_text` when a world or Tier-2 product declares a gesture.
    pub gestures: bool,
    pub tier2_stress_lab: bool,
    /// Whether the plan is one fixed text, which the shared text session shows.
    pub text_root: bool,
    pub literal_colours: bool,
    /// Emit DWARF line tables inside the release staticlib so macOS `dsymutil` captures Rust
    /// symbols before `strip -S -x` strips the shipping executable (`LLP 1258.002` D3).
    pub debug_info: bool,
    /// Enable `Host::Appkit` snapshot validation in `apple/src/snapshot.rs` (`LLP 1258.001` D1).
    pub appkit_host: bool,
    /// Inspect a staged plan with the installed Mac product's links.
    pub mac_updates: bool,
    /// A signed Mac product can request a check or read its progress.
    pub mac_delivery_check: bool,
    /// A virtualized AppKit list presents a local WebKit document on the worker.
    pub mac_reader: bool,
    /// An iOS app has documents of its own in an `iframe` (LLP 1253.002).
    pub reader: bool,
    pub reader_links: bool,
    pub reader_fetch: bool,
    /// Controls of the app cover an edge of an `iframe`.
    pub reader_edges: bool,
    /// An `iframe` tells the app that its document lost its process.
    pub reader_lost: bool,
    pub reader_place: bool,
    pub reader_selection: bool,
    pub mac_sidebar_list: bool,
    pub mac_sidebar_sections: bool,
    pub mac_sidebar_content: bool,
    pub mac_custom_sidebar: bool,
    pub mac_table: bool,
    pub mac_save: bool,
    pub mac_meter: bool,
    pub mac_presenter_title: bool,
    pub mac_combobox: bool,
    pub mac_access_sets: bool,
    pub mac_type_select: bool,
    pub access_disabled: bool,
    pub choice_keys: bool,
    /// The app uses the Mac key-view loop for group navigation.
    pub mac_key_groups: bool,
    pub mac_alert_quit: bool,
    pub mac_first_click: bool,
    /// An AppKit box moves under a drag and sends `swipeleft` or `swiperight`.
    pub mac_swipes: bool,
    pub font_smoothing: bool,
    pub list_strip: bool,
    pub list_marks: bool,
    pub list_pins: bool,
    pub list_selection: bool,
    pub list_primary: bool,
    /// One text selection goes through the rows of a list on AppKit.
    pub list_text: bool,
    pub selection_events: bool,
    pub scroll_drags: bool,
    pub snap_changes: bool,
    pub load_sizes: bool,
    pub mac_paragraph_menus: bool,
    pub mac_file_drops: bool,
    pub link_drags: bool,
    pub drag_results: bool,
    pub paste: bool,
    pub writing_suggestions: bool,
    pub paste_html: bool,
    pub paste_items: bool,
    pub composition: bool,
    pub field_length: bool,
    pub field_graphemes: bool,
    pub editor_find: bool,
    pub hint_size: bool,
    pub hint_choices: bool,
    pub apple_backdrop: bool,
    pub backdrop_colour: bool,
    pub platform_paint: bool,
    pub popover_side: bool,
    pub text_popover: bool,
    pub modal_panels: bool,
    pub popover_anchor: bool,
    pub popover_rect: bool,
    pub box_transforms: bool,
    pub list_transitions: bool,
    pub background_layers: bool,
    pub shared_labels: bool,
    pub box_edges: bool,
    pub scroll_clip: bool,
    pub hover_look: bool,
    pub focus_look: bool,
    pub scroll_zoom: bool,
    pub image_fade: bool,
    pub mac_margins: bool,
    pub mac_split_resize: bool,
    /// The app shows and hides the first column of a split.
    pub pane_choice: bool,
    pub visible_visits: bool,
    pub confirm_leave: bool,
    pub mac_replacements: bool,
    pub mac_focus: bool,
    pub focus_pairs: bool,
    pub event_facts: bool,
    pub mac_characters: bool,
    pub mac_before_unload: bool,
    pub mac_reports: bool,
    pub mac_relaunch: bool,
    pub mac_text_export: bool,
    pub mac_show_file: bool,
    pub document_commands: bool,
    pub mac_export_check: bool,
    pub markdown_runs: bool,
    pub geometry_observers: bool,
    /// Swift entry points that need the full session even in the minimal scene catalogue.
    pub host_requires_std: bool,
    pub visibility: bool,
    pub paint_order: bool,
    /// Enable `ibex-carrier` when `app.ibc` ships beside `app.contract` (LLP 1208, P9).
    pub ibex_carrier: bool,
    /// The app has a library of its own code (LLP 1279).
    pub app_code: bool,
    /// Step 5a compiled app-code host services linked pay-for-what-you-use (P9).
    pub app_services: exact_library_build::ServicesNeed,
    /// `app.ts` imports direct functions or tables from `app.rs` (`exact:app` / `exact:table`).
    pub app_direct: bool,
    pub app_http: bool,
    pub app_upload: bool,
    pub app_download: bool,
    /// The actor opens WebSockets.
    pub app_socket: bool,
    /// The bytecode keeps secrets, so the session links the Keychain store.
    pub app_secrets: bool,
    /// The `app.ts` sources that share one retained realm (LLP 1192 D1).
    pub data_actor: Vec<String>,
    /// The rows of `event_streams`, from `Manifest::native_streams`.
    pub event_streams: String,
    pub app_modules: bool,
    pub script_streams: bool,
    pub module_emissions: bool,
    pub mac_view_commands: bool,
    /// Resources that read one live stream share its provider call (LLP 1172.008.003 D4).
    pub shared_streams: bool,
    pub lossless_changes: bool,
    pub app_module_views: bool,
    pub native_measure: bool,
    /// The local or account collection shares one writer across windows (LLP 1172.009.001).
    pub account_windows: bool,
    /// A local collection whose app sends HTTP requests: its archive carries them.
    pub origin_requests: bool,
    pub clipboard_writer: bool,
    /// The `clipboard-html` feature links both sanitizers without the host command writer.
    pub clipboard_html: bool,
    pub copy_image: bool,
    /// The plan binds `wakelock`: the archive compiles its holders (`exact_wakelock`) and
    /// the app links `Wakelock.swift`.
    pub wakelock: bool,
    /// The app links `apple/sound` and the archive hands it the voice table's operations.
    pub sounds: bool,
    pub worker_haptics: bool,
    pub inline_atoms: bool,
    pub vertical_input: bool,
    pub field_decorations: bool,
    pub atom_press: bool,
    pub playback: crate::admit::Playback,
    pub header_default: bool,
    pub bar_priority: bool,
    pub bar_groups: bool,
    pub bar_placement: bool,
    pub toolbar_changes: bool,
    pub bar_axis: bool,
    pub back_display: bool,
    pub title_segments: bool,
    pub invokers: bool,
    pub layout_pan: bool,
    pub pinch: bool,
    pub interest: bool,
    pub file_picker: bool,
    pub file_folders: bool,
    pub file_photos: bool,
    pub show_picker: bool,
    pub file_cancel: bool,
    pub file_error: bool,
    pub slider_text: bool,
    pub slider_neutral: bool,
    pub select_push: bool,
    pub list_rotors: bool,
    pub glass_unions: bool,
    pub window_rotors: bool,
    pub slider_limits: bool,
    pub suggestions: bool,
    pub bound_path: bool,
    pub sizing_titles: bool,
    pub button_subtitles: bool,
    pub destructive_button: bool,
    pub button_hints: bool,
    pub access_options: bool,
    pub accessibility_actions: bool,
    pub date_picker: bool,
    pub color_well: bool,
    pub control_label: bool,
    pub select_control: bool,
    pub search_tokens: bool,
    pub live_options: bool,
    pub switch_control: bool,
    /// Whether a column or a row stands its boxes apart as SwiftUI does.
    pub system_spacing: bool,
    pub localized: bool,
    pub glass_availability: bool,
    pub screen_turn: bool,
    pub wall_clock: bool,
    pub frame_counts: bool,
    pub bundle_version: bool,
    pub update_refusals: bool,
    pub share_results: bool,
    pub url_results: bool,
    /// A `share` with an HTML version of its text.
    pub share_html: bool,
    /// A share whose list may contain an app path.
    pub share_files: bool,
    /// A `share` that names the picture for the sheet.
    pub share_preview: bool,
    /// A reveal with `then=`.
    pub reveal_results: bool,
    pub motion_transaction: bool,
    pub restart_session: bool,
    pub motion_results: bool,
    pub text_ranges: bool,
    pub range_frames: bool,
    pub scroll_metrics: bool,
    pub page_scroll: bool,
    pub swipe_toggles: bool,
    pub text_language: bool,
    pub text_size_limit: bool,
    pub text_line_ink: bool,
    pub forget: bool,
    pub picture_cache: bool,
    pub root_settings: bool,
    pub restoration_state: bool,
    pub kept_mutations: bool,
    /// A plan that opens a second window or scene and persists root state: its
    /// windows tell each other about a save (`exact_shared_settings`, LLP 1172.009 E7).
    pub shared_settings: bool,
    pub timer_delays: bool,
    /// Link the whole evaluator, for expressions that a signed update brings.
    pub any_expression: bool,
    pub queries: Option<Box<queries::Selection>>,
    pub mac_store: Option<PathBuf>,
    pub mac_store_package: Option<mac_store::Package>,
    /// Names of app calls routed to the native store.
    pub mac_store_sources: Vec<String>,
}

pub(super) fn keyed_translation(plan: &exact_plan::Plan) -> bool {
    use exact_core_plan::BindingKey;
    use exact_plan::RegionKind;
    plan.theme.is_empty()
        && plan.nodes.iter().enumerate().any(|(i, node)| {
            let Some(arm) = node.arm else { return false };
            if node.parent.is_some()
                || node.node_type != exact_schema::NodeType::View as u8
                || !node.handlers.is_empty()
                || !node.bindings.iter().any(|id| {
                    let b = plan.binding(id);
                    b.is_style(exact_schema::StyleId::Translate)
                        && exact_core_plan::literal_value(plan, &b).is_none()
                })
            {
                return false;
            }
            let parent = Some(exact_plan::NodesId(i as u32));
            let arms = std::iter::successors(Some(arm), |&a| plan.region(plan.arm(a).region).arm);
            arms.map(|a| plan.region(plan.arm(a).region).kind)
                .find(|kind| *kind != RegionKind::When)
                == Some(RegionKind::Each)
                && !plan.nodes.iter().any(|n| n.parent == parent)
                && !plan.regions.iter().any(|r| r.parent == parent)
        })
}

impl CoreArchivePlan {
    pub(super) fn screen_requests(&self) -> bool {
        self.wakelock || self.uikit.orientationlock || self.uikit.brightness
    }

    /// The literal session can decode only the tables of a single fixed label.
    pub fn fixed_text_root(plan: &exact_plan::Plan) -> bool {
        exact_core_plan::plain_text_root(plan)
            && plan.populated_tables_mask() & !exact_plan::input::TEXT_ROOT_TABLES == 0
    }

    fn product(&self, linked: bool) -> bool {
        linked || self.text_root || self.mac_dynamic(linked)
    }

    /// The switches for a product with generated links, including the
    /// hostless measurements that use a different executable profile.
    pub fn product_rustflags(&self) -> Vec<&'static str> {
        rustflags(self, Linkage::Generated)
    }

    /// A host that supplies its session needs the same scene rows as its Swift reader.
    pub fn embedded_rustflags(&self) -> Vec<&'static str> {
        rustflags(self, Linkage::AppOwned)
    }

    pub(super) fn select_controls(&mut self, hooks: &swift_hooks::SwiftHooks) {
        self.uikit.image_events = hooks.image_events.any();
        self.file_picker = hooks.file_picker;
        self.file_folders = hooks.file_folders;
        self.file_photos = hooks.file_photos;
        self.uikit.tab_placement = hooks.tab_placement;
        self.uikit.tab_customization = hooks.tab_customization;
        self.uikit.sidebar_content = hooks.sidebar_content;
        self.uikit.compact_tabs = hooks.compact_tabs;
        self.mac_file_drops = hooks.file_drops;
        self.link_drags = hooks.link_moves;
        self.drag_results = hooks.drag_results;
        self.file_cancel = hooks.file_cancel;
        self.file_error = hooks.file_error;
        self.slider_text = hooks.slider_text;
        self.slider_neutral = hooks.slider_neutral;
        self.select_push = hooks.select_push;
        self.uikit.select_wheel = hooks.select_wheel;
        self.uikit.slider_thumbless = hooks.slider_thumbless;
        self.slider_limits = hooks.slider_limits;
        self.suggestions = hooks.suggestions;
        self.uikit.inset_clip = hooks.inset_clip;
        self.text_size_limit = hooks.text_size_limit;
        self.text_line_ink = hooks.text_line_ink;
        self.date_picker = hooks.date_picker.any();
        self.uikit.multiple_dates = hooks.date_picker.multiple;
        self.color_well = hooks.color_well;
    }

    /// Read the stacking requirement from the same selection the engine will open.
    pub fn emit_links(
        &mut self,
        plan: &exact_plan::Plan,
        tier2: bool,
        scene_admission: Option<bool>,
        gaps: &mut exact_core_link::ProductGaps,
    ) -> std::result::Result<String, String> {
        use exact_core_link::Reach;
        use exact_core_plan::AdmissionHost::{AppKit, UIKit};
        let reach = if self.development {
            Reach::Development
        } else if self.any_expression {
            Reach::Expressions
        } else if self.uikit.delivery_check || self.mac_updates {
            Reach::Updates
        } else {
            Reach::Plan
        };
        let (links, mask) = exact_core_link::emit_apple_product(
            plan,
            self.images,
            tier2,
            if self.appkit_host { AppKit } else { UIKit },
            scene_admission,
            reach,
            self.uikit.app_intents,
            gaps,
        )?;
        self.restoration_state = plan.has_restoration_state();
        self.pinch = exact_core_plan::pinches(plan);
        self.layout_pan = exact_core_plan::presentation::conditional_pan(plan);
        self.invokers = exact_core_plan::native_tables::uses_invokers(plan);
        self.visibility =
            mask & exact_core_plan::HIDDEN_TEXT != 0 && exact_core_link::apple_visibility(plan);
        self.paint_order = mask & exact_core_plan::PAINT_ORDER != 0;
        Ok(links)
    }

    /// Whether a macOS archive built with `links` reads its links from the plan it opens.
    fn mac_dynamic(&self, linked: bool) -> bool {
        self.appkit_host && self.development && !linked
    }

    /// The minimal generated session omits styled text, identifier and window entry points.
    /// Swift link selection and the archive's Rust flags must agree on this ABI.
    pub fn uses_no_std(&self) -> bool {
        !self.development
            && !self.motion_transaction
            && !self.restart_session
            && !self.motion_results
            && !self.host_requires_std
            && !self.paint_order
            && !self.update_refusals
            && !self.bundle_version
            // The no_std engine sends no optional field of an event.
            && !self.event_facts
            && !self.root_settings
            && !self.restoration_state
            && !self.kept_mutations
            && !self.uikit.watch_state
            && !self.uikit.button_metrics
            && !self.uikit.widget_values
            && !self.uikit.activities
            && !self.images
            && !self.worlds
            && !self.tier2
            && !self.gestures
            && !self.ibex_carrier
            && !self.app_code
            && !self.app_modules
            && !self.clipboard_writer
            && !self.clipboard_html
            && !self.share_files
            && !self.show_picker
            && self.event_streams.is_empty()
            && self.queries.is_none()
            && self.mac_store.is_none()
            && self.catalogue == "rust"
            && self.piece == "session"
    }
}

/// Build the exact `cargo rustc` arguments for a single Apple Core-product staticlib
/// archive (`session`, `shown`, `inputs`, or `transport`), shared by iOS and macOS (`P11`).
pub fn core_archive_recipe(
    directory: &str,
    plan: &CoreArchivePlan,
    links_path: Option<&str>,
) -> Result<Vec<String>> {
    admit(plan.development, &plan.catalogue, &plan.piece)?;
    let screen = plan.screen_requests() || plan.uikit.scene_capture;
    reject_if!(links_path.is_none() && !plan.mac_dynamic(links_path.is_some()) && (plan.playback.needs_own_app() || plan.uikit.hatches || screen || plan.sounds || plan.reader || plan.uikit.shortcut_rows || plan.field_decorations || plan.inline_atoms) =>
        "Generate per-app links for media playback, hatches, shortcuts, field decorations, atom faces, an iframe, sounds, wakelock, orientationlock, screenbrightness or exactPage().screenCaptured.".into());
    let mut args = recipe_for_plan(directory, plan, links_path);
    if plan.debug_info {
        args.extend(strings(&[
            "--config",
            "profile.release.debug=\"line-tables-only\"",
        ]));
    }
    Ok(args)
}

/// The parts of the engine that a plan selects, whether or not its app has a collection.
/// Both archives take them from here. [`host_cfgs`] holds the flags of the ordinary archive
/// alone: the engine behind a collection has such a part in any case, or the app's check
/// refuses it beside a collection.
pub(super) fn plan_cfgs(plan: &CoreArchivePlan) -> impl Iterator<Item = &'static str> {
    let mac = plan.appkit_host;
    cfgs([
        (plan.picture_cache, "exact_picture_cache"),
        (plan.native_measure, "exact_native_measure"),
        (plan.visible_visits, "exact_visible_visits"),
        (plan.uikit.widget_values, "exact_widget_values"),
        (plan.uikit.tile_reorder, "exact_tile_reorder"),
        (plan.link_drags, "exact_link_drags"),
        (plan.drag_results, "exact_drag_results"),
        (plan.vertical_input, "exact_vertical_input"),
        (plan.select_control, "exact_select_control"),
        (plan.search_tokens, "exact_search_tokens"),
        (plan.destructive_button, "exact_destructive_button"),
        (
            plan.button_hints || plan.uikit.pointer_titles,
            "exact_advisory",
        ),
        (plan.uikit.pointer_titles, "exact_pointer_titles"),
        (plan.access_options, "exact_access_options"),
        (plan.list_rotors, "exact_list_rotors"),
        (plan.glass_unions, "exact_glass_unions"),
        (plan.window_rotors, "exact_window_rotors"),
        (plan.uikit.route_motion, "exact_route_motion"),
        (plan.accessibility_actions, "exact_accessibility_actions"),
        (plan.uikit.access_focus, "exact_access_focus"),
        (plan.focus_pairs, "exact_focus_pairs"),
        (plan.access_disabled, "exact_access_disabled"),
        (
            plan.uikit.scroll_drag_end || plan.scroll_drags,
            "exact_scroll_drags",
        ),
        (plan.uikit.press_detail, "exact_press_detail"),
        (plan.uikit.resource_usage, "exact_resource_usage"),
        (plan.snap_changes, "exact_snap_changes"),
        (plan.load_sizes, "exact_load_sizes"),
        (plan.event_facts, "exact_event_facts"),
        (plan.localized, "exact_localized"),
        (plan.bundle_version, "exact_bundle_version"),
        (plan.update_refusals, "exact_update_refusals"),
        (plan.literal_colours, "exact_no_scene_colours"),
        (mac, "exact_host_appkit"),
        (mac && plan.mac_margins, "exact_mac_margins"),
        (mac && plan.mac_relaunch, "exact_mac_relaunch"),
        (mac && plan.frame_counts, "exact_zero_frames"),
        (mac && plan.interest, "exact_interest"),
        (plan.apple_backdrop, "exact_apple_backdrop"),
        (plan.backdrop_colour, "exact_backdrop_colour"),
        (plan.platform_paint, "exact_platform_paint"),
        (plan.popover_side, "exact_popover_side"),
        (plan.text_popover, "exact_text_popover"),
        (plan.modal_panels, "exact_popovers"),
        (plan.popover_anchor, "exact_popover_anchor"),
        (plan.popover_rect, "exact_popover_rect"),
        (plan.box_transforms, "exact_box_transforms"),
        (plan.list_transitions, "exact_list_transitions"),
        (plan.background_layers, "exact_background_layers"),
        (plan.shared_labels, "exact_shared_labels"),
        (plan.box_edges, "exact_box_edges"),
        (plan.scroll_clip, "exact_scroll_clip"),
        (plan.hover_look, "exact_hover_look"),
        (plan.uikit.hover_pointer, "exact_hover_pointer"),
        (plan.focus_look, "exact_focus_look"),
        (plan.scroll_zoom, "exact_scroll_zoom"),
        (plan.image_fade, "exact_image_fade"),
        (plan.geometry_observers, "exact_geometry_observers"),
        (mac && plan.mac_paragraph_menus, "exact_mac_paragraph_menus"),
        (mac && plan.mac_focus, "exact_mac_focus"),
        (mac && plan.mac_characters, "exact_mac_characters"),
        // UIKit and AppKit share the sparse ComboReference table.
        (plan.mac_combobox, "exact_mac_combobox"),
        (mac && plan.mac_access_sets, "exact_access_sets"),
        (
            mac && plan.mac_sidebar_sections,
            "exact_mac_sidebar_sections",
        ),
        (mac && plan.mac_sidebar_list, "exact_mac_sidebar_list"),
        (mac && plan.mac_sidebar_content, "exact_sidebar_content"),
        (mac && plan.mac_custom_sidebar, "exact_custom_sidebar"),
        (mac && plan.mac_table, "exact_mac_table"),
        (mac && plan.mac_save, "exact_mac_save"),
        (mac && plan.mac_meter, "exact_mac_meter"),
        (mac && plan.mac_presenter_title, "exact_mac_presenter_title"),
        (mac && plan.mac_type_select, "exact_mac_type_select"),
        (mac && plan.mac_alert_quit, "exact_mac_alert_quit"),
        (mac && plan.mac_first_click, "exact_mac_first_click"),
        (!mac && plan.uikit.control_focus, "exact_control_focus"),
        (!mac && plan.uikit.control_events, "exact_control_events"),
        (plan.choice_keys, "exact_choice_keys"),
        (mac && plan.mac_key_groups, "exact_mac_key_groups"),
        (mac && plan.mac_swipes, "exact_mac_swipes"),
        (mac && plan.font_smoothing, "exact_font_smoothing"),
        (plan.list_strip, "exact_list_strip"),
        (plan.list_marks, "exact_list_marks"),
        (plan.list_pins, "exact_list_pins"),
        (plan.list_selection, "exact_list_selection"),
        (plan.list_primary, "exact_list_primary"),
        (mac && plan.list_text, "exact_list_text"),
        (plan.pane_choice, "exact_pane_choice"),
        (plan.confirm_leave, "exact_leave_reply"),
        (plan.range_frames, "exact_range_frames"),
        (plan.scroll_metrics, "exact_scroll_metrics"),
        (plan.page_scroll, "exact_page_scroll"),
        (plan.pinch || plan.development, "exact_pinch"),
        (plan.layout_pan || plan.development, "exact_layout_pan"),
        (plan.swipe_toggles, "exact_swipe_toggles"),
        (plan.text_language, "exact_text_language"),
        (plan.uikit.inset_clip, "exact_inset_clip"),
        (plan.text_size_limit, "exact_text_size_limit"),
        (plan.text_line_ink, "exact_text_line_ink"),
        (plan.slider_limits, "exact_slider_limits"),
        (plan.uikit.keyboard_context, "exact_keyboard_context"),
        (plan.suggestions, "exact_suggestions"),
    ])
}

fn host_cfgs(plan: &CoreArchivePlan, linkage: Linkage) -> impl Iterator<Item = &'static str> {
    let archive = linkage != Linkage::AppOwned;
    let linked = linkage == Linkage::Generated;
    let mac = plan.appkit_host;
    let mac_inputs = mac && archive && plan.piece == "inputs";
    let mac_calls = mac_inputs
        && (plan.ibex_carrier
            || plan.app_code
            || plan.mac_store.is_some()
            || plan.queries.is_some());
    cfgs([
        (plan.development, "exact_preview_clock"),
        (!mac && plan.development && archive, IOS_DEVELOPMENT),
        (plan.uikit.remote_tab_icons, "exact_tab_images"),
        (plan.mac_store.is_some(), "exact_mac_store"),
        (plan.queries.is_some(), "exact_live_queries"),
        (archive && plan.mac_dynamic(linked), DYNAMIC),
        (plan.development && linked, "exact_core_development"),
        (
            mac && plan.development && linkage == Linkage::Shared,
            "exact_names_issuers",
        ),
        (plan.shared_settings, SHARED_SETTINGS),
        (plan.markdown_runs, "exact_apple_markdown"),
        (plan.copy_image, "exact_copy_image"),
        (plan.share_results, "exact_share_results"),
        (
            plan.uikit.show_file || mac && plan.mac_show_file,
            "exact_show_file",
        ),
        (plan.url_results, "exact_url_results"),
        (plan.share_html, "exact_share_html"),
        (plan.share_files, "exact_share_files"),
        (plan.share_preview, "exact_share_preview"),
        (plan.show_picker, "exact_show_picker"),
        (plan.reveal_results, "exact_reveal_results"),
        (plan.restart_session, "exact_restart_session"),
        (plan.motion_results, "exact_motion_results"),
        (plan.motion_transaction, "exact_motion_transaction"),
        (plan.motion_transaction, "exact_apple_motion"),
        (plan.text_ranges, "exact_text_ranges"),
        (plan.selection_events, "exact_selection_events"),
        (plan.composition, "exact_composition"),
        (plan.sizing_titles, "exact_sizing_titles"),
        (plan.button_subtitles, "exact_button_subtitles"),
        (mac && plan.selection_events, "exact_mac_selection"),
        (plan.mac_file_drops, "exact_mac_file_drops"),
        (plan.paste, "exact_paste"),
        (plan.paste_html, "exact_paste_html"),
        (plan.paste_items, "exact_paste_items"),
        (plan.uikit.keyboard_accessory, "exact_keyboard_accessory"),
        (plan.uikit.inline_cancel, "exact_inline_cancel"),
        (plan.uikit.number_field, "exact_number_field"),
        (plan.writing_suggestions, "exact_writing_suggestions"),
        (mac && plan.mac_split_resize, "exact_mac_split_resize"),
        (mac && plan.mac_replacements, "exact_mac_replacements"),
        (mac && plan.toolbar_changes, "exact_mac_toolbar_changes"),
        (mac && plan.mac_before_unload, "exact_mac_before_unload"),
        (mac && plan.mac_reports, "exact_mac_reports"),
        (mac && plan.mac_text_export, "exact_mac_text_export"),
        (plan.document_commands, "exact_document_commands"),
        (mac && plan.mac_export_check, "exact_mac_export_check"),
        (mac && plan.mac_reader, "exact_mac_reader"),
        (!mac && plan.reader, "exact_reader"),
        (plan.reader_links, "exact_reader_links"),
        (plan.reader_fetch, "exact_reader_fetch"),
        (plan.reader_edges, "exact_reader_edges"),
        (plan.reader_lost, "exact_reader_lost"),
        (plan.reader_place, "exact_reader_place"),
        (plan.reader_selection, "exact_reader_selection"),
        (mac_inputs && plan.app_modules, "exact_mac_modules"),
        (plan.mac_view_commands, "exact_mac_view_commands"),
        (mac_calls && plan.data_actor.is_empty(), "exact_mac_calls"),
    ])
}

/// Compile one Apple Core-product staticlib archive for `plan` (e.g. `aarch64-apple-darwin`
/// on macOS) and return the path Cargo emitted (`LLP 1252` D1.2, `P11`). A macOS development
/// archive without `links_source` opens any plan (`LLP 1252` D1.3).
pub fn build_target_core_archive(
    out: &Path,
    plan: &CoreArchivePlan,
    links_source: Option<&str>,
) -> Result<PathBuf> {
    let (_, library) = admit(plan.development, &plan.catalogue, &plan.piece)?;
    fs::create_dir_all(out)?;
    let (cargo, args) = archive_command(out, plan, links_source)?;
    let recipe = out.join("host-recipe");
    let inputs = args.join(" ") + "\n" + links_source.unwrap_or_default();
    if plan.appkit_host {
        if let Some(why) = host_again(fs::read_to_string(&recipe).ok().as_deref(), &inputs) {
            eprintln!("{why}");
        }
    }
    let archive = if let Some(query) = &plan.queries {
        let output = catalogue::run_recipe_command(&query.data, cargo, "cargo", &args)?;
        artifact_archive(&output, queries::LIBRARY)
            .ok_or("Cargo reported no query product archive")?
    } else {
        run_archive(cargo, &args, library)?
    };
    if plan.appkit_host {
        fs::write(recipe, inputs)?;
    }
    Ok(archive)
}

/// What to say before a macOS host is compiled again for another recipe than the last time.
/// The links of a release hold the app's expressions, literal values among them.
pub(super) fn host_again(last: Option<&str>, inputs: &str) -> Option<String> {
    let last = last.filter(|last| *last != inputs)?;
    let names = |text: &str| -> std::collections::BTreeSet<_> {
        let recipe = text.lines().next().unwrap_or_default();
        let words = recipe.split(|c: char| !c.is_alphanumeric() && !"_-".contains(c));
        let flags = words.filter_map(|word| word.strip_prefix("exact_"));
        flags.map(|flag| flag.replace('_', " ")).collect()
    };
    let (old, new) = (names(last), names(inputs));
    let changed: Vec<_> = old.symmetric_difference(&new).map(String::as_str).collect();
    let (why, instead) = match changed.is_empty() {
        true => (
            "a release contains the app's expressions, and one of them, or a value in one, changed"
                .to_owned(),
            ". A build without --release compiles nothing after such an edit",
        ),
        false => (
            format!("the app uses other features ({})", changed.join(", ")),
            "",
        ),
    };
    Some(format!(
        "exact: compiling the macOS host again, because {why}. This can take a few minutes{instead}"
    ))
}

/// What to say before the first compile of a macOS host, which is silent for minutes.
pub(super) fn first_host(plan: &CoreArchivePlan, directory: &Path) -> Option<&'static str> {
    (plan.appkit_host && !directory.exists()).then_some(match plan.tier2 {
        true => "exact: compiling a macOS host that shapes this app's text. This takes a few minutes the first time",
        false => "exact: compiling a macOS host. This takes a few minutes the first time",
    })
}

pub(super) fn archive_command(
    out: &Path,
    plan: &CoreArchivePlan,
    links_source: Option<&str>,
) -> Result<(Command, Vec<String>)> {
    let generated = links_source
        .map(|source| core_links(out, source))
        .transpose()?;
    let directory = match plan.mac_dynamic(links_source.is_some()) {
        true => out.join(DYNAMIC_DIRECTORY),
        false => core_directory(out, plan.tier2),
    };
    if let Some(first) = first_host(plan, &directory) {
        eprintln!("{first}");
    }
    let mut args = core_archive_recipe(archive_path(&directory)?, plan, generated.as_deref())?;
    push_quick(&mut args, plan.quick);
    let mut cargo = if let Some(query) = &plan.queries {
        let (package, _) = admit(plan.development, &plan.catalogue, &plan.piece)?;
        queries::command(out, &directory, package, &plan.piece, query, &mut args)?
    } else {
        catalogue::device_cargo(&root(), &directory, &mut args)?
    };
    if let Some(store) = &plan.mac_store {
        if let Some(package) = &plan.mac_store_package {
            package.link(out, plan, &mut cargo, &mut args)?;
        }
        cargo
            .env("EXACT_MAC_STORE", store)
            .env("EXACT_MAC_STORE_SOURCES", plan.mac_store_sources.join("\n"));
    }
    if let Some(deploy) = &plan.deployment_target {
        cargo.env("MACOSX_DEPLOYMENT_TARGET", deploy);
    }
    Ok((cargo, args))
}

pub(super) fn run_archive(cargo: Command, args: &[String], library: &str) -> Result<PathBuf> {
    let messages = catalogue::run_recipe_command(&root(), cargo, "cargo", args)?;
    artifact_archive(&messages, library)
        .ok_or_else(|| Failure::Internal(format!("Cargo reported no {library} archive")))
}

// Escapes can hide a matching name or reason from the plain-text filter.
pub(super) fn artifacts<'a>(
    messages: &'a str,
    needle: &'a str,
) -> impl Iterator<Item = serde_json::Value> + 'a {
    messages
        .lines()
        .filter(move |line| {
            line.contains('\\') || line.contains(needle) && line.contains("\"compiler-artifact\"")
        })
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|row| row["reason"] == "compiler-artifact")
}

pub(super) fn archives<'a>(
    messages: &'a str,
    library: &'a str,
) -> impl Iterator<Item = PathBuf> + 'a {
    artifacts(messages, library)
        .filter(move |row| row["target"]["name"] == library)
        .filter_map(static_archive)
}

pub(super) fn static_archive(row: serde_json::Value) -> Option<PathBuf> {
    row["filenames"]
        .as_array()?
        .iter()
        .filter_map(|path| path.as_str())
        .map(Path::new)
        .find(|path| path.extension().is_some_and(|ext| ext == "a"))
        .map(Path::to_path_buf)
}

/// The chosen static library, where Cargo's own messages say it wrote it.
pub(super) fn artifact_archive(messages: &str, library: &str) -> Option<PathBuf> {
    archives(messages, library).last()
}
