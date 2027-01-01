//! The commands of `exact-core-link`, which a host's build script runs.
use crate as link;
use exact_core_plan::vocab::{PropId, StyleId};
use exact_core_plan::{self as features, native_tables, BindingKey};
use std::{fs, process, process::ExitCode};

type Predicate = fn(&exact_plan::Plan) -> bool;

// Keep the names sorted for binary search.
const FLAGS: &[(&str, Predicate)] = &[
    ("--has-accent-color", link::plan_uses_accent_color),
    ("--has-access-actions", features::swipes::android_actions),
    ("--has-access-sets", features::access_sets),
    ("--has-animation-start", link::plan_uses_animation_start),
    ("--has-app-sources", features::has_app_sources),
    ("--has-atom-faces", features::atom_faces),
    ("--has-atom-press", features::atom_press),
    ("--has-audio", native_tables::uses_audio),
    ("--has-backdrop-blur", link::plan_uses_progressive_blur),
    ("--has-background-layers", link::plan_uses_background_layers),
    ("--has-border-patterns", link::plan_uses_border_patterns),
    ("--has-box-lists", link::plan_uses_box_lists),
    ("--has-box-shadows", link::plan_uses_canvas_shadow),
    (
        "--has-bundle-version",
        features::host_facts::reads_bundle_version,
    ),
    ("--has-button-value", features::button_value),
    ("--has-caret-color", |plan| {
        plan.bindings
            .iter()
            .any(|b| b.is_style(StyleId::CaretColor))
    }),
    ("--has-catalogs", |plan| plan.locale.is_some()),
    ("--has-choice-keys", link::plan_uses_choice_keys),
    ("--has-clock", |plan| {
        // A sound has a time on the session's clock.
        !features::never_wakes(plan) || features::sounds_required(plan)
    }),
    ("--has-color-scheme", link::plan_uses_color_scheme),
    ("--has-colour-roles", link::plan_uses_android_palette),
    ("--has-composition", link::plan_uses_composition),
    ("--has-context-menus", link::plan_uses_context_menus),
    ("--has-date-picker", features::needs_date_picker),
    (
        "--has-delivery-refusals",
        features::host_facts::reads_delivery_refusal,
    ),
    ("--has-descriptions", features::descriptions),
    ("--has-dialog-backdrop", features::backdrops::has_backdrops),
    ("--has-dialogs", |plan| {
        link::plan_uses_dialogs(plan) || link::plan_uses_route_sheets(plan)
    }),
    ("--has-dials", exact_plan::Plan::has_dials),
    ("--has-disclosures", features::disclosures),
    ("--has-display-corner", features::uses_display_corner),
    ("--has-drag-timelines", link::plan_uses_drag_timelines),
    ("--has-event-facts", |plan| plan.reads_event_facts()),
    ("--has-exit-motion", link::plan_uses_exits),
    ("--has-field-commands", link::plan_uses_field_commands),
    ("--has-field-decorations", features::field_decorations),
    ("--has-field-sizing", link::plan_uses_growing_textarea),
    ("--has-file-drops", features::needs_file_drops),
    ("--has-file-folders", features::folder_input),
    ("--has-file-input", features::needs_file_picker),
    ("--has-focus-groups", link::plan_uses_focus_groups),
    ("--has-focus-pairs", link::plan_uses_focus_pairs),
    ("--has-focus-stops", features::has_focus_stops),
    ("--has-font-typography", link::plan_uses_android_typography),
    ("--has-fonts", link::plan_uses_custom_fonts),
    ("--has-forget", |plan| {
        features::calls_command(plan, exact_plan::FORGET)
    }),
    ("--has-frame-counts", features::host_facts::reads_frames),
    ("--has-frame-forms", |plan| {
        plan.nodes.iter().any(|node| {
            node.node_type == features::vocab::NodeType::WebView as u8
                && features::handles(plan, &node, exact_plan::EventKind::Navigate)
                && !link::reader::web_page(plan, &node)
        })
    }),
    ("--has-frame-tabs", link::reader::tabs),
    ("--has-frames", link::reader::selected),
    ("--has-full-size-sheets", |plan| {
        link::plan_uses_route_sheets(plan) && features::full_size_content(plan)
    }),
    ("--has-gradients", link::plan_uses_gradient),
    ("--has-haptic-commands", features::haptic_commands_required),
    ("--has-head", link::plan_uses_head),
    ("--has-hint-size", native_tables::android_hint_paint),
    ("--has-hit-slop", link::plan_uses_hit_slop),
    ("--has-hover-look", features::hover_looks),
    ("--has-hrefs", link::plan_uses_hrefs),
    ("--has-image-blur", link::plan_uses_foreground_blur),
    ("--has-image-events", link::plan_uses_image_events),
    ("--has-image-fade", features::image_fade),
    ("--has-image-sizes", native_tables::uses_image_sizes),
    ("--has-images", link::plan_uses_images),
    ("--has-inline-controls", link::plan_uses_inline_controls),
    ("--has-interest", features::interest_hints),
    ("--has-invokers", native_tables::uses_invokers),
    ("--has-kept-mutations", |plan| plan.has_kept_mutations()),
    ("--has-key-routes", link::android_key_routes),
    ("--has-key-shortcuts", features::key_shortcuts),
    ("--has-keyboard-dismissal", features::keyboard_dismissal),
    ("--has-keyframes", link::plan_uses_entry_keyframes),
    ("--has-large-text", link::plan_uses_large_text),
    ("--has-layout-motion", |plan| {
        features::presentation::uses_layout_motion(plan) || features::shared_elements(plan)
    }),
    ("--has-line-room", features::line_room),
    ("--has-link-role", link::plan_uses_link_role),
    ("--has-list-marks", features::lists::uses_marks),
    ("--has-list-pins", features::lists::uses_pins),
    ("--has-list-placement", features::lists::places),
    ("--has-list-reveals", link::plan_uses_element_scroll),
    ("--has-list-strip", features::lists::uses_strip),
    ("--has-list-transitions", |plan| {
        link::plan_uses_box_lists(plan) && features::presentation::uses_list_transition(plan)
    }),
    ("--has-live-options", |plan| {
        features::select_mounts(plan).next().is_some()
    }),
    ("--has-load-sizes", features::load_sizes),
    ("--has-markdown", features::shows_markdown),
    ("--has-markdown-field", link::plan_uses_markdown_field),
    ("--has-media-artwork", link::plan_uses_media_artwork),
    ("--has-media-seek", features::uses_media_seek),
    ("--has-motion-results", features::uses_motion_results),
    (
        "--has-motion-transaction",
        features::uses_motion_transaction,
    ),
    ("--has-native-slots", link::plan_uses_native_slots),
    ("--has-option-groups", |plan| {
        features::option_groups(plan).next().is_some()
    }),
    ("--has-option-lines", |plan| {
        features::option_lines(plan).next().is_some()
    }),
    ("--has-orientationlock", features::orientationlock_required),
    ("--has-own-spinbutton", features::own_spinbutton),
    ("--has-page", features::host_facts::reads_window_visibility),
    (
        "--has-page-keyframes",
        features::page_motion::has_page_motion,
    ),
    ("--has-page-scroll", link::plan_uses_page_scroll),
    ("--has-pan", features::presentation::hears_pan),
    ("--has-paragraphs", link::plan_uses_paragraphs),
    ("--has-pinch", features::pinches),
    ("--has-player-events", native_tables::uses_player_events),
    ("--has-point-reads", exact_core_plan::reads_points),
    ("--has-pointer-events", link::android_pointer_events),
    ("--has-pointer-facts", link::android_pointer_facts),
    ("--has-pointers", |plan| {
        let mut resources = plan.resources.iter();
        resources.any(|row| features::reads_pointers(plan, &row))
    }),
    ("--has-popover-anchor", |plan| {
        // A context menu opens at a point, as another menu opens at its anchor or its button.
        native_tables::popover_anchor(plan)
            || native_tables::names_popover_source(plan)
            || plan
                .bindings
                .iter()
                .any(|b| b.is_style(StyleId::PositionArea))
            || plan
                .bindings
                .iter()
                .any(|b| b.is_prop(PropId::ContextPopover))
                && plan.bindings.iter().any(|b| b.is_prop(PropId::Popover))
    }),
    ("--has-popovers", |plan| {
        plan.bindings.iter().any(|b| b.is_prop(PropId::Popover))
    }),
    ("--has-press-detail", |plan| plan.needs_press_detail()),
    ("--has-press-feedback", link::plan_uses_press_feedback),
    ("--has-progress", link::plan_uses_android_progress),
    ("--has-pull-refresh", link::plan_uses_refresh),
    ("--has-reduced-motion", link::plan_uses_reduced_motion),
    ("--has-resize", link::plan_uses_resize),
    ("--has-restoration-state", |plan| {
        plan.has_restoration_state()
    }),
    ("--has-reveal-results", |plan| {
        !plan.reveal_actions().is_empty()
    }),
    ("--has-root-settings", |plan| plan.root_settings_required()),
    ("--has-rounded-clips", link::plan_uses_android_rounded_clips),
    ("--has-route-sheets", link::plan_uses_route_sheets),
    ("--has-route-zoom", |plan| {
        plan.router.is_some()
            && plan
                .bindings
                .iter()
                .any(|b| b.is_prop(PropId::NavigationSource))
    }),
    ("--has-routes", |plan| plan.router.is_some()),
    ("--has-rtl-strip", features::lists::uses_rtl_strip),
    ("--has-scene-overflow", link::plan_uses_android_overflow),
    ("--has-screen-turn", |plan| {
        let mut resources = plan.resources.iter();
        resources.any(|row| features::reads_orientation(plan, &row))
    }),
    ("--has-scroll-clip", features::scroll_clip_margin),
    ("--has-scroll-drags", features::scroll_drags),
    ("--has-scroll-metrics", exact_core_plan::uses_scroll_metrics),
    ("--has-scroll-snap", native_tables::uses_scroll_snap),
    ("--has-scroll-zoom", features::max_zoom),
    ("--has-select", link::plan_uses_select),
    ("--has-selection-events", features::selection_events),
    ("--has-set-range-text", link::plan_uses_set_range_text),
    ("--has-set-scheme", link::plan_uses_set_scheme),
    ("--has-share", features::share_required),
    ("--has-shared-elements", features::shared_elements),
    ("--has-shared-settings", |plan| {
        plan.root_settings_required() && link::plan_opens_android_windows(plan)
    }),
    ("--has-sheet-stops", native_tables::limits_sheet_stops),
    ("--has-show-picker", features::uses_show_picker),
    ("--has-sizing-titles", features::sizing_titles),
    ("--has-slider", features::needs_slider),
    ("--has-snap-changes", features::snap_changes),
    ("--has-source-pictures", exact_plan::Plan::has_pictures),
    ("--has-status-bar-style", link::plan_uses_status_bar_style),
    ("--has-swipe-rows", features::swipes::has_delete_rows),
    (
        "--has-swipe-toggles",
        features::presentation::has_swipe_toggles,
    ),
    ("--has-text-box", |plan| {
        plan.bindings
            .iter()
            .any(|b| b.is_style(StyleId::TextBoxTrim))
    }),
    ("--has-text-decoration", link::plan_uses_text_decoration),
    ("--has-text-groups", |p| {
        features::uses_selection_group(p, false)
    }),
    ("--has-text-language", features::text_language),
    ("--has-text-line-ink", features::decoration_ink),
    ("--has-text-selection", features::uses_text_selection),
    ("--has-tier2", link::plan_needs_tier2_text),
    ("--has-tile-reorder", features::lists::uses_tile_reorder),
    ("--has-time-picker", features::needs_time_picker),
    ("--has-toggles", features::needs_toggle),
    ("--has-transforms", link::plan_uses_android_transforms),
    ("--has-two-states", features::two_states),
    ("--has-vectors", link::plan_uses_vectors),
    ("--has-vertical-input", link::plan_uses_vertical_input),
    ("--has-video", link::plan_uses_video),
    ("--has-video-alpha", native_tables::stacked_video),
    ("--has-video-controls", link::plan_uses_video_controls),
    ("--has-video-cuts", native_tables::video_cuts),
    ("--has-video-part", |plan| {
        native_tables::video_parts(plan).next().is_some()
    }),
    ("--has-video-picture", native_tables::android_picture),
    ("--has-video-policy", |plan| {
        plan.bindings
            .iter()
            .any(|b| b.is_prop(PropId::AudiovisualBackgroundPlaybackPolicy))
    }),
    ("--has-video-poster", native_tables::video_poster),
    ("--has-video-start", native_tables::video_start),
    ("--has-visibility", link::canvas_visibility),
    ("--has-wakelock", features::wakelock_required),
    ("--has-wall-clock", link::plan_uses_android_wall_clock),
    ("--has-window-requests", features::window_requests_required),
    ("--tier2-text", |plan| {
        let promotions = link::plan_tier2_text_promotions(plan);
        if !promotions.is_empty() {
            let diagnostic = link::format_tier2_promotion_diagnostic(&promotions);
            eprintln!("exact-core-link: {diagnostic}");
        }
        !promotions.is_empty()
    }),
];

/// The answer to a query that needs the plan alone, or `None` for another name.
pub fn answer(plan: &exact_plan::Plan, query: &str) -> Option<bool> {
    let row = FLAGS.binary_search_by_key(&query, |&(key, _)| key).ok()?;
    Some(FLAGS[row].1(plan))
}

type ValueQuery = fn(&exact_plan::Plan) -> String;

const VALUES: &[(&str, ValueQuery)] = &[
    ("--material-sp", material_sp),
    ("--plan-summary", |plan| plan_summary(plan, false)),
    ("--plan-summary-names", |plan| plan_summary(plan, true)),
];

fn value_query(name: &str) -> Option<ValueQuery> {
    VALUES
        .iter()
        .find_map(|&(key, query)| (key == name).then_some(query))
}

fn queries() -> String {
    let mut names: Vec<_> = FLAGS.iter().map(|&(name, _)| name).collect();
    names.extend(VALUES.iter().map(|&(name, _)| name));
    names.extend([
        "--has-android-picture-cache=<app.json>",
        "--has-background-playback=<app.json>",
        "--has-clipboard-writer=<app.json>",
        "--has-sounds=<app.json>",
    ]);
    names.sort_unstable();
    names.join(" ")
}

/// `args` starts with the program's name.
pub fn run(args: Vec<String>) -> ExitCode {
    if args.len() < 3 {
        eprintln!(
            "usage: exact-core-link <app.plan> <core-links.rs> [--images] [--tier2] [--app-module-development] | --font-stacks <app.plan> <out.json> | <query>... <app.plan>\nqueries: {}",
            queries()
        );
        process::exit(2);
    }
    if args[1].starts_with("--has-") || args[1] == "--tier2-text" || value_query(&args[1]).is_some()
    {
        let plan = read_plan(args.last().unwrap());
        let mut answers = Vec::new();
        for query in &args[1..args.len() - 1] {
            if let Some(render) = value_query(query) {
                answers.push(render(&plan));
                continue;
            }
            let flag = match query.as_str() {
                flag if flag.starts_with("--has-background-playback=") => {
                    let path = std::path::Path::new(flag.split_once('=').unwrap().1);
                    link::app_background_playback(&plan, path).unwrap_or_else(|e| fail(e))
                }
                flag if flag.starts_with("--has-clipboard-writer=") => {
                    let path = std::path::Path::new(flag.split_once('=').unwrap().1);
                    link::app_clipboard_writer(&plan, path).unwrap_or_else(|e| fail(e))
                }
                flag if flag.starts_with("--has-android-picture-cache=") => {
                    let path = std::path::Path::new(flag.split_once('=').unwrap().1);
                    let cache =
                        link::android_picture_cache(&plan, path).unwrap_or_else(|e| fail(e));
                    answers.push(cache.unwrap_or("0".into()));
                    continue;
                }
                flag if flag.starts_with("--has-sounds=") => {
                    let path = std::path::Path::new(flag.split_once('=').unwrap().1);
                    let session = link::app_sound_session(&plan, path);
                    answers.push(session.unwrap_or_else(|e| fail(e)).unwrap_or("0".into()));
                    continue;
                }
                name => answer(&plan, name).unwrap_or_else(|| {
                    eprintln!("unknown plan query: {query}");
                    process::exit(2)
                }),
            };
            answers.push(if flag { "1" } else { "0" }.to_owned());
        }
        println!("{}", answers.join(" "));
        return ExitCode::SUCCESS;
    }
    if args.len() == 4 && args[1] == "--font-stacks" {
        let stacks = link::serialize_custom_font_stacks(&read_plan(&args[2]));
        let written = stacks.map(|json| write(&args[3], json)).is_some();
        println!("{}", u8::from(written));
        return ExitCode::SUCCESS;
    }
    let plan = read_plan(&args[1]);
    let images = args.iter().skip(3).any(|a| a == "--images");
    let tier2 = args.iter().skip(3).any(|a| a == "--tier2");
    let emitted = if args[3..].iter().any(|s| s == "--app-module-development") {
        link::emit_module_development(&plan, images, tier2)
    } else {
        match (images, tier2) {
            (true, true) => link::emit_images_tier2(&plan),
            (true, false) => link::emit_images(&plan),
            (false, true) => link::emit_tier2(&plan),
            (false, false) => link::emit(&plan),
        }
    };
    let source =
        emitted.unwrap_or_else(|refusal| fail(format_args!("core link refused: {refusal}")));
    write(&args[2], source);
    ExitCode::SUCCESS
}

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("{message}");
    process::exit(1)
}

fn write(path: &str, bytes: impl AsRef<[u8]>) {
    fs::write(path, bytes).unwrap_or_else(|e| fail(format_args!("write {path}: {e}")));
}

fn read_plan(input: &str) -> exact_plan::Plan {
    let bytes = fs::read(input).unwrap_or_else(|e| fail(format_args!("read {input}: {e}")));
    exact_plan::Plan::decode(&bytes).unwrap_or_else(|e| fail(format_args!("decode {input}: {e}")))
}

fn material_sp(plan: &exact_plan::Plan) -> String {
    link::material_sp(plan).unwrap_or_else(|| "0".into())
}

fn plan_summary(plan: &exact_plan::Plan, include_names: bool) -> String {
    let mut summary = serde_json::json!({
        "appId": plan.app_id,
        "nodes": plan.nodes.len(),
        "bindings": plan.bindings.len(),
        "componentDefs": plan.component_defs.len(),
        "componentUses": plan.component_uses.len(),
    });
    if include_names {
        let mut names: Vec<_> = plan
            .component_defs
            .iter()
            .map(|d| plan.str(d.name))
            .collect();
        names.sort_unstable();
        summary["componentDefNames"] = names.into();
    }
    summary.to_string()
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
