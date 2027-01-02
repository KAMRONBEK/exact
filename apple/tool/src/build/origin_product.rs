//! An origin product links a session archive of its own.

use super::*;
use crate::selection::{OriginArchive, OriginCollection};

pub(super) const RESOURCE: &str = "origin.plan";
const ARCHIVE: &str = "exact_apple_origin";
pub(super) const START: &str = "_exact_apple_origin_start";
/// What makes the engine publish the lines that the uniform renderer draws.
pub(super) const TEXT: &str = "exact_tier2_text";
pub(super) const UNIFORM: &str = "exact-apple-session/uniform-text";

impl OriginArchive {
    pub(super) fn request_feature(self) -> &'static str {
        if self.header_secrets {
            "header-secrets"
        } else {
            "requests"
        }
    }

    pub(super) fn colour_suffix(self) -> String {
        selected([
            (self.code.theme_modes, "-theme-modes"),
            (self.code.dials, "-dials"),
        ])
        .collect()
    }

    pub(super) fn for_target(envelope: &[u8], plan: &CoreArchivePlan) -> Result<Self> {
        let mut archive = Self::for_envelope(envelope)?.with_updates(plan.mac_updates);
        if plan.any_expression {
            archive.code = archive.code.with_any_expression();
        }
        Ok(archive)
    }

    pub(crate) fn with_updates(mut self, updates: bool) -> Self {
        self.code.paged |= updates;
        self.code.rereads |= updates;
        self.code.shared_answers |= updates;
        self.code.code_shapes |= updates;
        self.bundle_version |= updates;
        self
    }
}

/// Both the registry reader and the nested account reader use this archive's code storage.
pub(super) fn select_code(cargo: &mut std::process::Command, archive: OriginArchive) {
    cargo.env("EXACT_ORIGIN_CODE", archive.code.to_string());
}

/// Link the Notebook origin product for SDK qualification and size recording.
#[doc(hidden)]
pub fn build(options: Options) -> Result<Product> {
    reject_if!(options.reference || options.development =>
        "origin qualification requires a release host");
    link_notebook(options, BuildAction::LinkOrigin)
}

#[derive(Clone, Copy)]
pub(super) struct Probe<'a> {
    pub name: &'a str,
    pub source: &'a Path,
}

pub(super) fn qualification<'a>(action: &BuildAction<'a>) -> (bool, Option<Probe<'a>>) {
    match action {
        BuildAction::LinkOrigin => (true, None),
        BuildAction::LinkOriginProbe(probe) => (true, Some(*probe)),
        #[cfg(test)]
        BuildAction::OriginLinkSeed { origin, .. } => (*origin, None),
        _ => (false, None),
    }
}

/// Build simulator-only instrumentation with the release flags and a separate bundle identity.
#[doc(hidden)]
pub fn build_probe(name: &str, source: &Path) -> Result<Product> {
    reject_if!(name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-') =>
        "choose a nonempty probe name with lowercase letters, digits or hyphens".into());
    link_notebook(
        Options::release(true),
        BuildAction::LinkOriginProbe(Probe { name, source }),
    )
}

fn link_notebook(options: Options, action: BuildAction<'_>) -> Result<Product> {
    let source = root().join("apps/notes/fixtures/local/app.contract");
    options.link_standalone("notebook", &source, action)
}

/// The switches of a collection's engine.
pub fn target_flags(plan: &CoreArchivePlan) -> Vec<&'static str> {
    let mut flags = Vec::new();
    catalogue_flags(&mut flags, &plan.catalogue, plan.images);
    let markdown = plan.appkit_host && flags.contains(&"exact_native");
    flags.extend(core_product::plan_cfgs(plan));
    if plan.app_code {
        flags.extend(plan.app_services.cfgs().flat_map(|name| ["--cfg", name]));
    }
    flags.extend(cfgs([
        (
            !(plan.system_spacing || plan.development),
            super::NO_SYSTEM_SPACING,
        ),
        // A local collection samples its own clock. The account door opens
        // each engine with the session clock, which also reads the languages.
        (
            plan.piece == "account-origin" && plan.wall_clock,
            "exact_wall_clock",
        ),
        (
            plan.piece == "account-origin" && (plan.screen_turn || plan.glass_availability),
            "exact_account_display",
        ),
        (plan.tier2, TEXT),
        (plan.appkit_host && plan.development, "exact_names_issuers"),
        (plan.development, "exact_preview_clock"),
        (plan.root_settings, "exact_root_settings"),
        (
            // A relaunch hands each window's page and saved state to the next process.
            plan.restoration_state || plan.mac_updates && plan.mac_relaunch,
            "exact_restoration_state",
        ),
        (plan.kept_mutations, "exact_kept_mutations"),
        (
            plan.kept_mutations && !plan.development,
            "exact_kept_release",
        ),
        (markdown, "exact_apple_markdown"),
        (plan.interest, "exact_invokers"),
        (plan.app_code, "exact_app_library"),
        (
            plan.app_http && (plan.app_code || plan.ibex_carrier),
            "exact_app_http",
        ),
        (
            plan.app_direct && plan.app_code && plan.ibex_carrier,
            "exact_app_direct",
        ),
        (
            plan.piece != "account-origin" && plan.app_socket,
            "exact_app_socket",
        ),
        (
            plan.piece != "account-origin" && (!plan.data_actor.is_empty() || plan.script_streams),
            "exact_data_actor",
        ),
        (plan.app_upload && plan.ibex_carrier, "exact_app_upload"),
        (plan.app_download && plan.ibex_carrier, "exact_app_download"),
        // An account app keeps secrets too, and its door owns the carrier.
        (plan.app_secrets, "exact_app_secrets"),
        (plan.mac_updates, "exact_origin_updates"),
        (plan.mac_updates && plan.ibex_carrier, "exact_update_script"),
        (
            plan.mac_updates && plan.ibex_carrier,
            "exact_update_collection",
        ),
        (
            plan.mac_updates && plan.ibex_carrier && plan.app_http,
            "exact_update_http",
        ),
    ]));
    flags
}

pub(super) fn account_actor(sources: &[String], sockets: bool, args: &mut Vec<String>) {
    args.extend([
        "--features".into(),
        if sockets {
            "account-sockets"
        } else {
            "account-actor"
        }
        .into(),
    ]);
    actor_sources(sources, args);
}

fn actor_sources(sources: &[String], args: &mut Vec<String>) {
    let sources = sources.join("\n");
    args.extend([
        "--config".into(),
        format!("env.EXACT_DATA_ACTOR.value={sources:?}"),
        "--config".into(),
        "env.EXACT_DATA_ACTOR.force=true".into(),
    ]);
}

pub(super) fn target_directory(
    out: &Path,
    selected: OriginArchive,
    timer: bool,
    plan: &CoreArchivePlan,
    flags: &[&str],
) -> PathBuf {
    let private = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").map(PathBuf::from);
    let mut directory =
        archive_directory(out, private.as_deref(), false, (selected.collection, timer));
    directory.as_mut_os_string().push(selected.colour_suffix());
    if plan.ibex_carrier {
        directory.as_mut_os_string().push("-script");
    }
    if plan.app_modules {
        directory.as_mut_os_string().push("-app-modules");
    }
    if plan.script_streams {
        directory.as_mut_os_string().push("-streams");
    }
    if plan.app_socket {
        directory.as_mut_os_string().push("-socket");
    }
    if !plan.data_actor.is_empty() {
        let key =
            exact_apple_stamp::host_manifest::sha256_hex(plan.data_actor.join("\n").as_bytes());
        directory
            .as_mut_os_string()
            .push(format!("-actor-{}", &key[..12]));
    }
    if !flags.is_empty() || plan.debug_info {
        // Each set of choices has a folder of its own, so a change of plan rebuilds nothing else.
        let choices = [
            plan.development,
            plan.debug_info,
            plan.app_module_views,
            plan.account_windows,
            plan.origin_requests,
            selected.header_secrets,
            plan.uniform,
        ];
        let set = format!("{flags:?}{choices:?}{}", selected.code);
        let set = exact_apple_stamp::host_manifest::sha256_hex(set.as_bytes());
        directory
            .as_mut_os_string()
            .push(format!("-{}-{}", plan.catalogue, &set[..12]));
    }
    directory
        .as_mut_os_string()
        .push(super::streams::archive_suffix(&plan.event_streams));
    directory
}

/// Build the `exact-apple-origin` staticlib archive for a specific target triple (`aarch64-apple-darwin`
/// on macOS) with the plan's selected scene catalogue (`vectors`, `images`, `native_hints`,
/// `typography`, `scene_admission`) and return its path (`LLP 1252` Slice 2).
pub fn build_target_origin_archive_with_options(
    out: &Path,
    envelope: &[u8],
    timer: bool,
    plan: &CoreArchivePlan,
) -> Result<(PathBuf, String, String)> {
    let selected = OriginArchive::for_target(envelope, plan)?;
    let mut flags = target_flags(plan);
    let directory = target_directory(out, selected, timer, plan, &flags);
    let dir_str = directory
        .to_str()
        .ok_or("the origin output path is not UTF-8")?;
    let account = plan.piece == "account-origin";
    let (package, library) = if account {
        ("exact-apple-account-origin", "exact_apple_account_origin")
    } else {
        ("exact-apple-origin", ARCHIVE)
    };
    let mut args = rust_archive_in(&plan.target, dir_str, package);
    if !account {
        args.extend(strings(selected.collection.features()));
        if !plan.data_actor.is_empty() {
            args.extend(strings(&["--features", "data-actor"]));
            actor_sources(&plan.data_actor, &mut args);
        } else if plan.ibex_carrier {
            args.extend(strings(&["--features", "script"]));
        }
        if plan.script_streams {
            args.extend(strings(&["--features", "script-streams"]));
        }
        if timer {
            args.extend(strings(&["--features", "timer"]));
        }
        if plan.app_modules {
            args.extend(strings(&["--features", "app-modules"]));
        }
        if plan.origin_requests {
            args.extend(strings(&["--features", selected.request_feature()]));
        }
        if plan.clipboard_writer {
            args.extend(strings(&[
                "--features",
                "exact-apple-session/clipboard-writer",
            ]));
        }
        if plan.app_module_views {
            args.extend(strings(&[
                "--features",
                "exact-apple-session/app-module-views",
            ]));
        }
    }
    super::streams::archive(&plan.event_streams, &mut args, &mut flags);
    if account && plan.app_modules {
        args.extend(strings(&["--features", "account-modules"]));
    }
    if account && !plan.data_actor.is_empty() {
        account_actor(&plan.data_actor, plan.app_socket, &mut args);
    }
    if plan.account_windows {
        args.extend(strings(&["--features", "windows"]));
    }
    if plan.uniform {
        args.extend(strings(&["--features", UNIFORM]));
    }
    if plan.debug_info {
        args.push("--config".into());
        args.push("profile.release.debug=\"line-tables-only\"".into());
    }
    flags.extend_from_slice(release_size_flags(&plan.target, plan.development));
    push_rustflags(&mut args, &flags);
    push_own_std(&mut args, &plan.target, plan.development);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), Path::new(dir_str), &mut args)?;
    select_code(&mut cargo, selected);
    if let Some(deploy) = &plan.deployment_target {
        cargo.env("MACOSX_DEPLOYMENT_TARGET", deploy);
    }
    let archive_path = core_product::run_archive(cargo, &args, library)?;
    return_if!(account => Ok((archive_path, String::new(), String::new())));
    let ((reg_h, reg_swift), _) = crate::selection::swift_origin_registry(envelope)?;
    let reg_swift = reg_swift
        .replace("import UIKit\n", "import AppKit\n")
        .replace(
            "extension SessionView { func presentEntries() throws {} }\n",
            "",
        );
    Ok((archive_path, reg_h, reg_swift))
}

/// The archive an origin product links: an account product's own unit in place of the
/// origin archive, so one origin archive carries the session's entries.
pub(super) fn product_archive(
    out: &Path,
    target: &str,
    catalogue: &str,
    piece: &str,
    (probe, origin, hooks): (bool, &origin::Origin, &swift_hooks::SwiftHooks),
    updates: bool,
    development: bool,
) -> Result<PathBuf> {
    let selected = origin.archive.with_updates(updates);
    match origin.account {
        Some(_) => delivery::build_archive(
            target,
            "account-origin",
            Some(account_archive(catalogue, selected, origin, hooks)),
            development,
        ),
        None => archive(
            out,
            (target, development),
            catalogue,
            piece,
            (probe, selected, hooks),
        ),
    }
}

/// What Cargo builds the engine of [`product_archive`] with.
pub(super) fn product_recipe(
    out: &Path,
    target: (&str, bool),
    (catalogue, piece): (&str, &str),
    (origin, hooks): (&origin::Origin, &swift_hooks::SwiftHooks),
) -> Result<Vec<String>> {
    let (_, args) = match origin.account {
        Some(_) => {
            let account = account_archive(catalogue, origin.archive, origin, hooks);
            delivery::archive_command(target.0, "account-origin", Some(account), target.1)?
        }
        None => command(
            out,
            target,
            (catalogue, piece),
            (false, origin.archive, hooks),
        )?,
    };
    Ok(args)
}

pub(super) fn account_archive<'a>(
    catalogue: &'a str,
    archive: OriginArchive,
    origin: &'a origin::Origin,
    hooks: &swift_hooks::SwiftHooks,
) -> delivery::AccountArchive<'a> {
    delivery::AccountArchive {
        app_modules: hooks.app_modules,
        native_measure: hooks.native_measure,
        uniform: hooks.uniform,
        opening_display: hooks.owner.insets.opening_display,
        app_socket: hooks.app_socket,
        app_code: hooks.app_code,
        app_http: hooks.app_http,
        picture_cache: hooks.picture_cache.is_some(),
        app_services: hooks.app_services,
        restoration_state: hooks.state_only_scene,
        catalogue,
        archive,
        origin,
        update_plan: matches!(hooks.delivery, swift_hooks::DeliveryHooks::Account { .. }),
        update_script: hooks.checks_script(),
        button_hints: hooks.button_hints,
        pointer_titles: hooks.pointer_titles,
        access_options: hooks.access_options,
        list_rotors: hooks.list_rotors,
        combobox: hooks.combobox,
        glass_unions: hooks.glass_unions,
        window_rotors: hooks.window_rotors,
        route_motion: hooks.route_motion,
        accessibility_actions: hooks.accessibility_actions,
        access_focus: hooks.access_focus,
        focus_pairs: hooks.focus_pairs,
        control_events: hooks.control_events,
        access_disabled: hooks.access_disabled,
        link_moves: hooks.link_moves,
        drag_results: hooks.drag_results,
        choice_keys: hooks.choice_keys,
        press_detail: hooks.press_detail,
        hover_pointer: hooks.hover_pointer,
        pointer_events: hooks.pointer_events,
        pointer_samples: hooks.pointer_samples,
        touch_facts: hooks.touch_facts,
        context_events: hooks.context_events,
        apple_backdrop: hooks.apple_backdrop,
        backdrop_colour: hooks.backdrop_colour,
        platform_paint: hooks.platform_paint,
        popover_side: hooks.popover_side,
        popover_anchor: hooks.popover_anchor,
        popover_rect: hooks.popover_rect,
        box_transforms: hooks.box_transforms,
        list_transitions: hooks.list_transitions,
        background_layers: hooks.background_layers,
        live_options: hooks.live_options,
        search_tokens: hooks.owner.search_tokens,
    }
}

pub(super) fn archive(
    out: &Path,
    target: (&str, bool),
    catalogue: &str,
    piece: &str,
    selection: (bool, OriginArchive, &swift_hooks::SwiftHooks),
) -> Result<PathBuf> {
    let (cargo, args) = command(out, target, (catalogue, piece), selection)?;
    core_product::run_archive(cargo, &args, ARCHIVE)
}

pub(super) fn command(
    out: &Path,
    (target, development): (&str, bool),
    (catalogue, piece): (&str, &str),
    (probe, selected, hooks): (bool, OriginArchive, &swift_hooks::SwiftHooks),
) -> Result<(std::process::Command, Vec<String>)> {
    let mut flags = Vec::new();
    let images = selected.list_selection && hooks.images;
    catalogue_flags(&mut flags, catalogue, images);
    let needs_native = selected.list_selection
        || selected.markdown_runs
        || selected.slider_limits
        || hooks.list_rotors
        || hooks.combobox
        || hooks.glass_unions
        || hooks.route_motion
        || selected.keyboard_context
        || selected.suggestions
        || hooks.gestures
        || hooks.select_control
        || hooks.apple_backdrop
        || hooks.press_detail
        || hooks.context_events
        || hooks.hover_pointer
        || hooks.pointer_events
        || hooks.access_focus
        || hooks.control_events;
    // Native controls also carry typography, including the line height for system gaps.
    let supported = (!needs_native || flags.contains(&"exact_native"))
        && (!(selected.system_spacing || selected.text_language || selected.text_line_ink)
            || flags.contains(&"exact_typography"));
    reject_if!(!supported || !matches!(piece, "shown" | "inputs") =>
        "The iOS collection host needs the shown or inputs archive, but this plan selects {catalogue}/{piece}.");
    let private = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").map(PathBuf::from);
    let mut directory = archive_directory(
        out,
        private.as_deref(),
        probe,
        (selected.collection, hooks.clock),
    );
    directory.as_mut_os_string().push(selected.colour_suffix());
    if images {
        directory.as_mut_os_string().push("-img");
    }
    if catalogue != "rust" {
        directory.as_mut_os_string().push(format!("-{catalogue}"));
    }
    if hooks.account_windows {
        directory.as_mut_os_string().push("-windows");
    }
    if hooks.app_modules {
        directory.as_mut_os_string().push("-app-modules");
    }
    if hooks.gestures {
        directory.as_mut_os_string().push("-gestures");
    }
    for (needed, suffix, flag) in [
        (
            hooks.native_measure,
            "-native-measure",
            "exact_native_measure",
        ),
        (development, "-development", IOS_DEVELOPMENT),
        (development, "", "exact_preview_clock"),
        (selected.kept_mutations, "-kept", "exact_kept_mutations"),
        (
            selected.kept_mutations && !development,
            "",
            "exact_kept_release",
        ),
        (selected.widget_values, "-widgets", "exact_widget_values"),
        (hooks.link_moves, "-link-moves", "exact_link_drags"),
        (hooks.drag_results, "-drag-results", "exact_drag_results"),
        (selected.markdown_runs, "-markdown", "exact_apple_markdown"),
        (hooks.select_control, "-select", "exact_select_control"),
        (hooks.owner.search_tokens, "-tokens", "exact_search_tokens"),
        (hooks.live_options, "-live-options", "exact_live_options"),
        (hooks.press_detail, "-press-detail", "exact_press_detail"),
        (hooks.choice_keys, "-choices", "exact_choice_keys"),
        (
            hooks.apple_backdrop,
            "-apple-backdrop",
            "exact_apple_backdrop",
        ),
        (
            hooks.backdrop_colour,
            "-backdrop-colour",
            "exact_backdrop_colour",
        ),
        (
            hooks.platform_paint,
            "-platform-paint",
            "exact_platform_paint",
        ),
        (hooks.popover_side, "-popover-side", "exact_popover_side"),
        (
            hooks.popover_anchor,
            "-popover-anchor",
            "exact_popover_anchor",
        ),
        (hooks.popover_rect, "-popover-rect", "exact_popover_rect"),
        (
            hooks.box_transforms,
            "-box-transforms",
            "exact_box_transforms",
        ),
        (
            hooks.list_transitions,
            "-list-transitions",
            "exact_list_transitions",
        ),
        (
            hooks.background_layers,
            "-background-layers",
            "exact_background_layers",
        ),
        (hooks.hover_pointer, "-hover-pointer", "exact_hover_pointer"),
        (hooks.pointer_events, "-pointer", "exact_pointer_events"),
        (hooks.pointer_samples, "-samples", "exact_pointer_samples"),
        (hooks.touch_facts, "-touch-facts", "exact_touch_facts"),
        (hooks.context_events, "-context", "exact_context_events"),
        (
            hooks.button_hints || hooks.pointer_titles,
            "-advisory",
            "exact_advisory",
        ),
        (hooks.pointer_titles, "-titles", "exact_pointer_titles"),
        (hooks.access_options, "-access", "exact_access_options"),
        (hooks.list_rotors, "-list-rotors", "exact_list_rotors"),
        (hooks.combobox, "-combobox", "exact_mac_combobox"),
        (hooks.glass_unions, "-glass-unions", "exact_glass_unions"),
        (hooks.window_rotors, "-window-rotors", "exact_window_rotors"),
        (hooks.route_motion, "-route-motion", "exact_route_motion"),
        (
            hooks.accessibility_actions,
            "-access-actions",
            "exact_accessibility_actions",
        ),
        (hooks.access_focus, "-access-focus", "exact_access_focus"),
        (hooks.focus_pairs, "-focus-pairs", "exact_focus_pairs"),
        (
            hooks.control_events,
            "-control-events",
            "exact_control_events",
        ),
        (
            hooks.access_disabled,
            "-access-disabled",
            "exact_access_disabled",
        ),
        (
            selected.button_subtitles,
            "-subtitles",
            "exact_button_subtitles",
        ),
        (
            hooks.picture_cache.is_some(),
            "-pictures",
            "exact_picture_cache",
        ),
        (selected.root_settings, "-settings", "exact_root_settings"),
        (
            hooks.state_only_scene,
            "-restore",
            "exact_restoration_state",
        ),
        (selected.localized, "-localized", "exact_localized"),
        (selected.text_language, "-language", "exact_text_language"),
        (selected.box_edges, "-box-edges", "exact_box_edges"),
        (selected.scroll_clip, "-scroll-clip", "exact_scroll_clip"),
        (selected.hover_look, "-hover-look", "exact_hover_look"),
        (selected.focus_look, "-focus-look", "exact_focus_look"),
        (selected.scroll_zoom, "-scroll-zoom", "exact_scroll_zoom"),
        (selected.image_fade, "-image-fade", "exact_image_fade"),
        (selected.text_line_ink, "-line-ink", "exact_text_line_ink"),
        (selected.inset_clip, "-inset-clip", "exact_inset_clip"),
        (
            selected.text_size_limit,
            "-text-size",
            "exact_text_size_limit",
        ),
        (
            selected.conditional_pan || development,
            "-conditional-pan",
            "exact_layout_pan",
        ),
        (
            selected.slider_limits,
            "-slider-limits",
            "exact_slider_limits",
        ),
        (
            selected.keyboard_context,
            "-keyboard-context",
            "exact_keyboard_context",
        ),
        (selected.suggestions, "-suggestions", "exact_suggestions"),
        (
            selected.shared_labels,
            "-shared-labels",
            "exact_shared_labels",
        ),
        (selected.list_pins, "-list-pins", "exact_list_pins"),
        (
            selected.update_refusals,
            "-refusals",
            "exact_update_refusals",
        ),
        (selected.bundle_version, "-version", "exact_bundle_version"),
        (
            selected.list_selection,
            "-list-selection",
            "exact_list_selection",
        ),
        (
            hooks.collection_script,
            "-script-streams",
            "exact_data_actor",
        ),
        (hooks.app_code, "-app-code", "exact_app_library"),
        (
            hooks.app_code && hooks.app_http,
            "-app-http",
            "exact_app_http",
        ),
        (selected.list_primary, "-list-primary", "exact_list_primary"),
        (hooks.uniform, "-uniform", TEXT),
    ] {
        if needed {
            directory.as_mut_os_string().push(suffix);
            flags.extend(["--cfg", flag]);
        }
    }
    if hooks.app_code {
        let suffix = hooks.app_services.folder_suffix();
        directory.as_mut_os_string().push(suffix);
        flags.extend(hooks.app_services.cfgs().flat_map(|name| ["--cfg", name]));
    }
    if selected.system_spacing {
        directory.as_mut_os_string().push("-spacing");
    } else {
        flags.extend(["--cfg", NO_SYSTEM_SPACING]);
    }
    let directory = directory
        .to_str()
        .ok_or("the origin output path is not UTF-8")?;
    let mut args = rust_archive_in(target, directory, "exact-apple-origin");
    if probe {
        args.extend(strings(&["--features", "startup-probe"]));
    }
    args.extend(strings(selected.collection.features()));
    if hooks.account_windows {
        args.extend(strings(&["--features", "windows"]));
    }
    if hooks.collection_script {
        args.extend(strings(&["--features", "script-streams"]));
    } else if hooks.app_modules {
        args.extend(strings(&["--features", "app-modules"]));
    }
    if hooks.clock {
        args.extend(strings(&["--features", "timer"]));
    }
    if hooks.gestures {
        args.extend(strings(&["--features", "exact-apple-session/gestures"]));
    }
    if hooks.uniform {
        args.extend(strings(&["--features", UNIFORM]));
    }
    flags.extend_from_slice(release_size_flags(target, development));
    push_rustflags(&mut args, &flags);
    push_own_std(&mut args, target, development);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), Path::new(directory), &mut args)?;
    select_code(&mut cargo, selected);
    Ok((cargo, args))
}

pub(super) fn archive_directory(
    out: &Path,
    private: Option<&Path>,
    probe: bool,
    (collection, timer): (OriginCollection, bool),
) -> PathBuf {
    let name = match collection {
        OriginCollection::Flat => "rust-origin",
        OriginCollection::Projected => "rust-origin-projected",
        OriginCollection::Notebook => "rust-origin-notebook",
    };
    let name = if timer {
        format!("{name}-timer")
    } else {
        name.to_owned()
    };
    match private {
        Some(private) if probe => private.join(format!("{name}-probes")),
        Some(private) => private.join(name),
        None if probe => product_directory("simulator-notebook-origin-probes").join(name),
        None => out.join(name),
    }
}

pub(super) fn link(args: &mut Vec<String>, bundle: &Path, origin: &origin::Origin) -> Result<()> {
    let start = match origin.account {
        Some(_) => super::account_origin::START,
        None => START,
    };
    args.extend(strings(&["-Xlinker", "-u", "-Xlinker", start]));
    fs::write(bundle.join(RESOURCE), &origin.envelope).map_err(Into::into)
}

/// The fonts that the lines of glyphs name, from the view that `prefix` names.
pub fn fonts(prefix: &str, header: &mut String, swift: &mut String) {
    *header += &swift_hooks::TIER2_TEXT_C_HEADER.replace("exact_session_", prefix);
    for name in ["font_ref", "tier2_invalidate_env"] {
        *swift += &format!("let exact_session_{name} = {prefix}{name}\n");
    }
}

pub fn identifiers(header: &mut String, swift: &mut String) {
    *header += "ExactIdentifierCursor *exact_origin_view_identifiers(void *, ExactIdentifierCursor *, void *, ExactIdentifierReceive);\n";
    *swift += "let exact_session_identifiers = exact_origin_view_identifiers\n";
}

/// Session aliases shared by the AppKit and UIKit Origin hosts.
pub fn origin_session_links(header: &mut String, swift: &mut String, clock: bool) {
    *header += "#include \"Origin.h\"\n";
    if clock {
        *header += "bool exact_origin_view_live_clock(void *, double (*)(void));\n";
        *header += "bool exact_origin_view_deadline(void *, double, double *, double *);\n";
        *header += "bool exact_origin_view_wake(void *, double);\n";
    }
    let mut alias = |name: &str| {
        use std::fmt::Write;
        let _ = writeln!(swift, "let exact_session_{name} = exact_origin_view_{name}");
    };
    for name in [
        "resize",
        "run",
        "take",
        "free",
        "error",
        "acknowledge",
        "refuse",
        "scrolled",
        "press",
        "text",
    ] {
        alias(name);
    }
    if clock {
        for name in ["live_clock", "deadline", "wake"] {
            alias(name);
        }
    }
}

pub(super) fn navigation(header: &mut String, registry: &mut String, windows: bool) {
    header.push_str("bool exact_origin_view_back(void *);\n\
        int32_t exact_origin_view_attach_inspector(void *, uint64_t, ExactContentOwnerId, bool);\n\
        bool exact_origin_view_traverse(void *, ExactSceneAcknowledgement, uint32_t, uint64_t, uint64_t);\n\
        bool exact_origin_view_dismiss_modal(void *, uint64_t, uint32_t);\n\
        int32_t exact_origin_view_set_modal_bounds(void *, uint32_t, float, float);\n\
        const uint8_t *exact_origin_view_url(void *, size_t *);\n");
    for entry in [
        "back",
        "attach_inspector",
        "traverse",
        "dismiss_modal",
        "set_modal_bounds",
        "url",
    ] {
        registry.push_str(&format!(
            "let exact_session_{entry} = exact_origin_view_{entry}\n"
        ));
    }
    if windows {
        header.push_str("void *exact_origin_view_join(void *, uint64_t, float, float, float, ExactStyledMeasure);\n\
            uint32_t exact_origin_view_take_window_intent(void *, const uint8_t **, size_t *, const uint8_t **, size_t *, bool *, uint64_t *);\n");
    }
}

pub(super) fn startup(
    header: &mut String,
    swift: &mut String,
    sources: &mut Vec<PathBuf>,
    options: Options,
    clock: bool,
    probe: Option<Probe<'_>>,
    account: Option<(&str, bool)>,
) {
    if let Some((record, windows)) = account {
        return super::account_origin::startup(header, swift, sources, record, windows);
    }
    origin_session_links(header, swift, clock);
    if options.development {
        *header += "bool exact_origin_view_development_sites(void *, const uint8_t *, size_t);\n";
        *swift += r#"let exact_session_development_sites = exact_origin_view_development_sites
@MainActor func installOriginSites(_: OriginStartup, _ session: UnsafeMutableRawPointer) throws {
  try SessionView.installDevelopmentSites(session)
}
"#;
    }
    *swift += r#"@inline(__always) func appSceneDelegate(_: SceneDelegate.Type) -> AnyClass { originSceneDelegate(OriginStartup.self) }
@inline(__always) func defersAppSession(_: SessionView.Type) -> Bool { true }
func createAppSession(_ b: UnsafePointer<UInt8>?, _ n: Int, _ id: UInt64, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { preconditionFailure("mount a certified origin session") }
let exact_session_scroll_quiet = exact_origin_view_scroll_quiet
let exact_session_scroll_interactive = exact_origin_view_scroll_interactive
let exact_session_take_renewed = exact_origin_view_take_renewed
"#;
    if options.simulator {
        *header += "#include \"Clock.h\"\n";
        sources.push(root().join("apple/tool/tests/origin/Observe.swift"));
    } else {
        *swift += "@inline(__always) func originStartupWitness(_ startup: OriginStartup, _ event: String) {}\n";
    }
    if let Some(probe) = probe {
        *header += include_str!("../../tests/origin/Probe.h");
        sources.push(probe.source.to_owned());
    } else {
        sources.push(root().join("apple/swift/OriginStartup.swift"));
        if options.simulator {
            *swift += "@inline(__always) func originProbeControl(_ startup: OriginStartup, _ control: OriginProbeControl) {}\n";
            *swift += "@inline(__always) func originProbeDraft(_ app: SessionView, _ draft: UITextField) {}\n";
            *swift +=
                "@inline(__always) func originProbeTouch(_ app: SessionView, _ name: String) {}\n";
            *swift += "@inline(__always) func originProbeBackground(_ app: SessionView) {}\n";
        }
        *swift += "@inline(__always) func originProbeReading(_ startup: OriginStartup) -> [String: Any] { [:] }\n@inline(__always) func originProbeTeardown(_ startup: OriginStartup, _ write: @escaping () -> Void) {}\n";
    }
}
