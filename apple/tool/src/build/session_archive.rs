//! Standalone sessions that need code outside the prebuilt catalogues.
use super::{
    catalogue, catalogue_flags, core_product, push_rustflags, rust_archive_in, swift_hooks,
};
use crate::{root, Result};
use exact_core_plan::host_facts::PRODUCTION;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct SessionArchive {
    pub field_defaults: bool,
    pub functions: bool,
    pub live_reads: bool,
    pub system_spacing: bool,
    pub rereads: bool,
    pub shared_answers: bool,
    pub timeouts: bool,
    pub scalars: bool,
    pub date_styles: bool,
    pub route_results: bool,
    pub send_keys: bool,
    pub skipped_lists: bool,
    pub code_shapes: bool,
    pub file_drops: bool,
    pub link_moves: bool,
    pub drag_results: bool,
    pub gestures: bool,
    pub restart_session: bool,
    pub motion_results: bool,
    pub motion_transaction: bool,
    pub layout_pan: bool,
    pub pinch: bool,
    pub ibex_carrier: bool,
    pub app_code: bool,
    pub app_services: exact_library_build::ServicesNeed,
    pub app_direct: bool,
    pub delivery_check: bool,
    pub update_script: bool,
    pub app_http: bool,
    pub app_upload: bool,
    pub app_download: bool,
    pub app_secrets: bool,
    pub select_control: bool,
    pub live_options: bool,
    pub search_tokens: bool,
    pub keyboard_context: bool,
    pub shared_labels: bool,
    pub suggestions: bool,
    pub inset_clip: bool,
    pub text_size_limit: bool,
    pub text_line_ink: bool,
    pub button_subtitles: bool,
    pub switch_control: bool,
    pub grouped_rows: bool,
    pub key_routes: bool,
    pub hover_pointer: bool,
    pub pointer_events: bool,
    pub pointer_samples: bool,
    pub touch_facts: bool,
    pub context_events: bool,
    pub shortcuts: bool,
    pub button_hints: bool,
    pub pointer_titles: bool,
    pub access_options: bool,
    pub list_rotors: bool,
    pub combobox: bool,
    pub glass_unions: bool,
    pub window_rotors: bool,
    pub route_motion: bool,
    pub accessibility_actions: bool,
    pub access_focus: bool,
    pub focus_pairs: bool,
    pub control_events: bool,
    pub access_disabled: bool,
    pub choice_keys: bool,
    pub press_detail: bool,
    pub apple_backdrop: bool,
    pub backdrop_colour: bool,
    pub platform_paint: bool,
    pub modal_panels: bool,
    pub popover_side: bool,
    pub popover_anchor: bool,
    pub popover_rect: bool,
    pub box_transforms: bool,
    pub list_transitions: bool,
    pub background_layers: bool,
    pub box_edges: bool,
    pub scroll_clip: bool,
    pub hover_look: bool,
    pub focus_look: bool,
    pub scroll_zoom: bool,
    pub image_fade: bool,
    pub localized: bool,
    pub wall_clock: bool,
    pub page: bool,
    pub visible_visits: bool,
    pub frame_counts: bool,
    pub activities: bool,
    pub markdown_runs: bool,
    pub bundle_version: bool,
    pub update_refusals: bool,
    pub development: bool,
}

/// Opt-in pre-warm of the `ibex-carrier` staticlibs for full-stack apps (`LLP 1208`, `P9`).
/// Never run during default `prebuild` so pure Contract+Rust users pay zero Ibex build cost.
pub fn prebuild_ibex_carrier(simulator: bool) -> Result<()> {
    let target = super::catalogue::target(simulator);
    for piece in ["session", "shown", "images_shown"] {
        SessionArchive {
            ibex_carrier: true,
            ..Default::default()
        }
        .build(target, "rust-native", piece)?;
    }
    Ok(())
}

impl SessionArchive {
    #[cfg(test)]
    pub(super) fn for_plan(
        plan: &exact_plan::Plan,
        ibex_carrier: bool,
        development_app: Option<&Path>,
    ) -> Option<Self> {
        Self::for_plan_with_code(plan, ibex_carrier, false, development_app)
    }

    pub(super) fn for_plan_with_code(
        plan: &exact_plan::Plan,
        ibex_carrier: bool,
        app_code: bool,
        development_app: Option<&Path>,
    ) -> Option<Self> {
        let box_transforms = exact_core_link::plan_uses_box_lists(plan);
        let archive = Self {
            // An update can introduce the first read of the installed build flavor.
            development: development_app.is_some_and(|app| {
                plan.resources.iter().any(|row| {
                    plan.str(row.source) == "exactDelivery"
                        && plan.field_index(row.ty, PRODUCTION).is_some()
                }) || contract::delivery_file(app).is_file()
            }),
            pinch: development_app.is_some() || exact_core_plan::pinches(plan),
            layout_pan: development_app.is_some()
                || exact_core_plan::presentation::conditional_pan(plan),
            field_defaults: !plan.declared_defaults().is_empty(),
            functions: !plan.functions.is_empty(),
            live_reads: plan.has_live_sources(),
            system_spacing: exact_core_plan::needs_system_spacing(plan),
            rereads: plan.has_http_context(),
            shared_answers: plan.shares_answers(),
            timeouts: plan.has_timeouts(),
            scalars: !plan.scalar_counts.is_empty(),
            date_styles: !plan.date_styles.is_empty(),
            route_results: plan.has_route_results(),
            send_keys: plan.has_send_keys(),
            skipped_lists: plan.has_skipped_lists(),
            // An edit can make bodies long enough to share.
            code_shapes: development_app.is_some() || plan.shares_code_shapes(),
            file_drops: crate::selection::file_drops(plan),
            link_moves: crate::selection::link_moves(plan),
            drag_results: crate::selection::drag_results(plan),
            gestures: swift_hooks::needs_gesture_bridge(plan),
            restart_session: exact_core_link::plan_restarts_session(plan),
            motion_results: exact_core_plan::uses_motion_results(plan),
            motion_transaction: exact_core_plan::uses_motion_transaction(plan),
            ibex_carrier,
            app_code,
            app_services: exact_library_build::ServicesNeed::default(),
            app_direct: false,
            delivery_check: false,
            update_script: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
            select_control: crate::selection::select_control(plan, false, false),
            live_options: exact_core_plan::select_mounts(plan).next().is_some(),
            search_tokens: exact_core_plan::search_tokens(plan),
            keyboard_context: crate::selection::keyboard_context(plan),
            shared_labels: crate::selection::shared_labels(plan),
            suggestions: crate::selection::suggestions(plan),
            inset_clip: exact_core_plan::inset::inset_clip(plan),
            text_size_limit: exact_core_plan::text_size_limit(plan),
            text_line_ink: exact_core_plan::decoration_ink(plan),
            button_subtitles: exact_core_plan::button_subtitles(plan),
            switch_control: crate::selection::switch_control(plan, false, false),
            grouped_rows: exact_core_plan::presentation::has_grouped_rows(plan),
            key_routes: crate::selection::window_keys(plan),
            hover_pointer: super::hover_look::pointer(plan),
            pointer_events: exact_core_plan::pointer_events(plan),
            pointer_samples: plan.names_samples(),
            touch_facts: plan.reads_touch_facts(),
            context_events: crate::selection::context_events(plan),
            shortcuts: crate::selection::shortcuts(plan),
            button_hints: crate::selection::control_hints(plan),
            pointer_titles: crate::selection::pointer_titles(plan),
            access_options: exact_core_plan::access_options(plan),
            list_rotors: exact_core_plan::list_rotors(plan),
            combobox: crate::selection::combobox(plan),
            glass_unions: exact_core_plan::glass_unions(plan),
            window_rotors: exact_core_plan::window_rotors(plan),
            route_motion: exact_core_plan::page_motion::has_page_motion(plan),
            accessibility_actions: exact_core_plan::accessibility_actions(plan),
            access_focus: crate::selection::accessibility_focus(plan),
            focus_pairs: plan.reads_focus_pairs(),
            control_events: crate::selection::control_events(plan),
            access_disabled: crate::selection::access_disabled(plan),
            choice_keys: crate::selection::choice_keys(plan),
            press_detail: plan.needs_press_detail(),
            apple_backdrop: super::scene_headers::holds_backdrops(plan, false),
            backdrop_colour: exact_core_plan::backdrops::names_colour(plan, "ios"),
            platform_paint: exact_core_plan::uses_platform_paint(plan, "ios"),
            modal_panels: crate::selection::modal_panels(plan),
            popover_side: crate::selection::popover_side(plan),
            popover_anchor: crate::selection::popover_anchor(plan),
            popover_rect: crate::selection::popover_rect(plan),
            box_transforms,
            list_transitions: box_transforms
                && exact_core_plan::presentation::uses_list_transition(plan),
            background_layers: crate::selection::background_layers(plan),
            box_edges: crate::selection::box_edges(plan),
            scroll_clip: exact_core_plan::scroll_clip_margin(plan),
            hover_look: exact_core_plan::hover_looks(plan),
            focus_look: crate::selection::focus_look(plan),
            scroll_zoom: exact_core_plan::max_zoom(plan),
            image_fade: exact_core_plan::image_fade(plan),
            markdown_runs: crate::selection::markdown_labels(plan),
            update_refusals: exact_core_plan::host_facts::reads_delivery_refusal(plan),
            bundle_version: exact_core_plan::host_facts::reads_bundle_version(plan),
            localized: exact_origin_state::time::reads_region(plan),
            wall_clock: crate::selection::reads_wall_clock(plan),
            page: exact_core_plan::host_facts::reads_window_visibility(plan),
            visible_visits: exact_core_plan::host_facts::reads_visible_visits(plan),
            frame_counts: exact_core_plan::host_facts::reads_frames(plan),
            activities: exact_core_plan::uses_activities(plan),
        };
        (archive != Self::default()).then_some(archive)
    }

    pub(super) fn recipe(
        self,
        base: &str,
        target: &str,
        catalogue: &str,
        piece: &str,
    ) -> (String, String, Vec<String>) {
        let mut dir = format!("{base}/{catalogue}");
        let mut features = Vec::new();
        let prefix = match piece {
            "session" | "image_reports" => "",
            _ => "exact-apple-session/",
        };
        if self.gestures {
            dir.push_str("-gestures");
            features.push(format!("{prefix}gestures"));
        }
        if self.ibex_carrier {
            dir.push_str("-ibex");
            features.push(format!("{prefix}ibex-carrier"));
        }

        let share = catalogue == "rust-share";
        if share {
            features.push(format!("{prefix}share-handler"));
            if piece == "account_origin" {
                dir.push_str("-account");
            }
        }

        let mut flags = super::session_readers([
            self.field_defaults,
            self.functions,
            self.live_reads,
            self.system_spacing || self.development,
            self.rereads,
            self.timeouts,
            self.scalars,
            self.date_styles,
            self.route_results,
            self.shared_answers,
            self.send_keys,
            self.skipped_lists,
            self.code_shapes,
        ]);
        if self.date_styles {
            dir.push_str("-dates");
        }
        if self.route_results {
            dir.push_str("-results");
        }
        if self.send_keys {
            dir.push_str("-send-keys");
        }
        if self.skipped_lists {
            dir.push_str("-skipped-lists");
        }
        if self.code_shapes {
            dir.push_str("-code-shapes");
        }
        if self.functions {
            dir.push_str("-functions");
        }
        if self.field_defaults {
            dir.push_str("-defaults");
        }
        if self.scalars {
            dir.push_str("-scalars");
        }
        if self.field_defaults || self.functions || self.scalars || share {
            flags.extend_from_slice(super::release_size_flags(target, self.development));
        }
        if self.rereads {
            dir.push_str("-rereads");
        }
        if self.shared_answers {
            dir.push_str("-answers");
        }
        if self.live_reads {
            dir.push_str("-live");
        }
        if self.system_spacing {
            dir.push_str("-spacing");
        }
        if self.timeouts {
            dir.push_str("-timeouts");
        }
        catalogue_flags(&mut flags, catalogue, false);
        let shortcuts = self.shortcuts && !flags.contains(&"exact_native");
        for (needed, suffix, flag) in [
            (self.restart_session, "-restart", "exact_restart_session"),
            (
                self.motion_results,
                "-motion-results",
                "exact_motion_results",
            ),
            (
                self.motion_transaction,
                "-motion",
                "exact_motion_transaction",
            ),
            (self.motion_transaction, "", "exact_apple_motion"),
            (self.file_drops, "-file-drops", "exact_mac_file_drops"),
            (self.link_moves, "-link-moves", "exact_link_drags"),
            (self.drag_results, "-drag-results", "exact_drag_results"),
            (
                self.layout_pan || self.development,
                "-layout-pan",
                "exact_layout_pan",
            ),
            (self.pinch, "-pinch", "exact_pinch"),
            (shortcuts, "-shortcuts", "exact_shortcuts"),
            (
                self.button_hints || self.pointer_titles,
                "-advisory",
                "exact_advisory",
            ),
            (self.pointer_titles, "-titles", "exact_pointer_titles"),
            (self.access_options, "-access", "exact_access_options"),
            (self.list_rotors, "-list-rotors", "exact_list_rotors"),
            (self.combobox, "-combobox", "exact_mac_combobox"),
            (self.glass_unions, "-glass-unions", "exact_glass_unions"),
            (self.window_rotors, "-window-rotors", "exact_window_rotors"),
            (self.route_motion, "-route-motion", "exact_route_motion"),
            (
                self.accessibility_actions,
                "-access-actions",
                "exact_accessibility_actions",
            ),
            (self.access_focus, "-access-focus", "exact_access_focus"),
            (self.focus_pairs, "-focus-pairs", "exact_focus_pairs"),
            (
                self.control_events,
                "-control-events",
                "exact_control_events",
            ),
            (
                self.access_disabled,
                "-access-disabled",
                "exact_access_disabled",
            ),
            (self.press_detail, "-press-detail", "exact_press_detail"),
            (self.choice_keys, "-choices", "exact_choice_keys"),
            (
                self.apple_backdrop,
                "-apple-backdrop",
                "exact_apple_backdrop",
            ),
            (
                self.backdrop_colour,
                "-backdrop-colour",
                "exact_backdrop_colour",
            ),
            (
                self.platform_paint,
                "-platform-paint",
                "exact_platform_paint",
            ),
            (self.modal_panels, "-modal-panels", "exact_popovers"),
            (self.popover_side, "-popover-side", "exact_popover_side"),
            (
                self.popover_anchor,
                "-popover-anchor",
                "exact_popover_anchor",
            ),
            (self.popover_rect, "-popover-rect", "exact_popover_rect"),
            (
                self.box_transforms,
                "-box-transforms",
                "exact_box_transforms",
            ),
            (
                self.list_transitions,
                "-list-transitions",
                "exact_list_transitions",
            ),
            (
                self.background_layers,
                "-background-layers",
                "exact_background_layers",
            ),
            (catalogue.ends_with("-images"), "", "exact_vector_images"),
            (self.delivery_check, "-delivery", "exact_delivery_check"),
            (self.update_script, "-update-script", "exact_update_script"),
            (self.app_code, "-app-code", "exact_app_library"),
            (self.app_services.timers, "-timers", "exact_app_timers"),
            (self.app_services.life, "-life", "exact_app_life"),
            (
                self.app_services.secrets,
                "-lib-secrets",
                "exact_app_library_secrets",
            ),
            (self.app_services.files, "-files", "exact_app_files"),
            (self.app_services.background, "-bg", "exact_app_background"),
            (self.app_services.packages, "-pkgs", "exact_app_packages"),
            (self.app_services.platform, "-plat", "exact_app_platform"),
            (self.app_services.streams, "-streams", "exact_app_streams"),
            (self.app_services.refresh, "-refresh", "exact_app_refresh"),
            (self.app_services.sockets, "-sockets", "exact_app_sockets"),
            (self.app_direct, "-app-direct", "exact_app_direct"),
            (self.app_http, "-http", "exact_app_http"),
            (self.app_upload, "-upload", "exact_app_upload"),
            (self.app_download, "-download", "exact_app_download"),
            (self.app_secrets, "-secrets", "exact_app_secrets"),
            (self.markdown_runs, "-markdown", "exact_apple_markdown"),
            (self.development, "-development", super::IOS_DEVELOPMENT),
            (self.development, "", "exact_preview_clock"),
            (self.key_routes, "-keys", "exact_key_routes"),
            (self.hover_pointer, "-hover-pointer", "exact_hover_pointer"),
            (self.pointer_events, "-pointer", "exact_pointer_events"),
            (self.pointer_samples, "-samples", "exact_pointer_samples"),
            (self.touch_facts, "-touch-facts", "exact_touch_facts"),
            (self.context_events, "-context", "exact_context_events"),
            (self.select_control, "-select", "exact_select_control"),
            (self.search_tokens, "-tokens", "exact_search_tokens"),
            (self.live_options, "-live-options", "exact_live_options"),
            (
                self.keyboard_context,
                "-keyboard-context",
                "exact_keyboard_context",
            ),
            (self.suggestions, "-suggestions", "exact_suggestions"),
            (self.shared_labels, "-shared-labels", "exact_shared_labels"),
            (self.box_edges, "-box-edges", "exact_box_edges"),
            (self.scroll_clip, "-scroll-clip", "exact_scroll_clip"),
            (self.hover_look, "-hover-look", "exact_hover_look"),
            (self.focus_look, "-focus-look", "exact_focus_look"),
            (self.scroll_zoom, "-scroll-zoom", "exact_scroll_zoom"),
            (self.image_fade, "-image-fade", "exact_image_fade"),
            (self.inset_clip, "-inset-clip", "exact_inset_clip"),
            (self.text_size_limit, "-text-size", "exact_text_size_limit"),
            (self.text_line_ink, "-line-ink", "exact_text_line_ink"),
            (
                self.button_subtitles,
                "-subtitles",
                "exact_button_subtitles",
            ),
            (self.switch_control, "-switch", "exact_switch_control"),
            (self.grouped_rows, "-grouped", "exact_grouped_rows"),
            (
                self.bundle_version,
                "-bundle-version",
                "exact_bundle_version",
            ),
            (self.localized, "-localized", "exact_localized"),
            (self.wall_clock, "-wall-clock", "exact_wall_clock"),
            (self.update_refusals, "-refusals", "exact_update_refusals"),
            (self.page || self.frame_counts, "-page", "exact_page"),
            (
                self.visible_visits,
                "-visible-visits",
                "exact_visible_visits",
            ),
            (self.frame_counts, "-frame-counts", "exact_frame_counts"),
            (self.activities, "-activities", "exact_activities"),
        ] {
            if needed {
                dir.push_str(suffix);
                flags.extend(["--cfg", flag]);
            }
        }
        let package = format!("exact-apple-{}", piece.replace('_', "-"));
        let mut args = rust_archive_in(target, &dir, &package);
        if !features.is_empty() {
            args.extend(["--features".into(), features.join(",")]);
        }
        push_rustflags(&mut args, &flags);
        super::push_own_std(&mut args, target, self.development);
        args.push("--message-format=json-render-diagnostics".into());
        (package, format!("exact_apple_{piece}"), args)
    }

    pub(super) fn build(self, target: &str, catalogue: &str, piece: &str) -> Result<PathBuf> {
        let workspace = root();
        let directory = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("target/skelios"));
        let base = directory
            .to_str()
            .ok_or("the session archive path is not UTF-8")?;
        let (_, library, mut args) = self.recipe(base, target, catalogue, piece);
        let cargo = catalogue::device_cargo(&workspace, &directory, &mut args)?;
        core_product::run_archive(cargo, &args, &library)
    }
}

#[cfg(test)]
#[path = "session_archive_tests.rs"]
mod tests;
