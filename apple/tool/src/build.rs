use crate::selection;
use crate::{artifact, ledger, root, run, run_swift, sdk_tool, strings, Failure, Result};
use exact_op::Outcome;
use exact_plan::EventKind;
use exact_scene::{EXGL_SWIFT, MOTION_SWIFT, SHADOW_SWIFT};
use prebuilt::ResidentKind;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use swift_hooks::swift;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub simulator: bool,
    pub development: bool,
    pub reference: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Product {
    pub bundle: PathBuf,
    pub executable: PathBuf,
    pub identifier: String,
    pub executable_bytes: u64,
    pub bundle_bytes: u64,
    pub ledger: BTreeMap<String, u64>,
}

fn write_pretty(path: impl AsRef<Path>, value: &impl Serialize) -> Result<()> {
    let json = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn prebuild(simulator: bool) -> Result<()> {
    prepare_catalogue(simulator).map(drop)
}

pub(crate) use catalogue::prepare as prepare_catalogue;
pub use catalogue::{prepare_host as prebuild_host, HostInputs};
pub use exact_apple_stamp::plist::xml_escape;
pub use session_archive::prebuild_ibex_carrier;
#[cfg(test)]
mod tier2_plan_check;
#[cfg(test)]
pub(crate) use tier2_plan_check::core_product_tier2_plan_check;

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
pub(crate) use catalogue::device_cargo;
#[cfg(target_os = "macos")]
pub use catalogue::inputs::build_environment;
pub fn prebuild_resident() -> Result<()> {
    prebuilt::prepare(|_| Ok(())).map(|_| ())
}

include!("build/archive_recipes.rs");

pub mod account_origin;
mod admission;
mod ahap;
pub mod appkit;
mod auth;
mod canvas;
pub mod clipboard;
pub mod delivery;
pub(crate) mod haptics;
mod motion;
pub mod native_session;
pub mod native_views;
mod sdui;
mod world;
mod world_target;
pub use canvas::typecheck_caltrain_canvas_inputs;
pub use world::{check_worlds, link_swift_product, world_surface_selector};
pub use world_target::build_target_world_archive_with_options;
pub(crate) mod button_metrics;
mod captured_inputs;
pub use captured_inputs::{emit_installers, CapturedInputs, LinkSelection};
#[cfg_attr(not(unix), path = "build/catalogue_remote.rs")]
mod catalogue;
mod core_product;
pub mod mac_store;
pub use core_product::{
    build_app_core, build_app_core_from, build_app_core_seed, build_core, build_core_seed,
    build_dev_device, build_observed_pair, build_path, build_simulator_app,
    build_target_core_archive, build_tier2, core_archive_recipe, link_wall_clock, select_code,
    CoreArchivePlan,
};
pub mod dev_host;
pub(crate) mod images;
pub mod module_pack;
pub use images::{image_loader_swift, plan_uses_image_load, uses_image_data, ImageEvents};
mod origin;
pub use origin::{admit_ios_collection, collection_declaration_range, fixed_answers};
mod list_placement;
mod origin_product;
pub use origin_product::{
    build as build_origin_product, build_probe as build_origin_probe,
    build_target_origin_archive_with_options, identifiers as origin_identifiers,
    origin_session_links,
};
mod app_bytecode;

pub mod actor;

pub const APP_HTTP_STUB: &str = "@inline(__always) func installIbexHTTP(_ worker: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? { worker }\n";
pub const APP_HTTP_HEADER: &str = "bool exact_http_sender_install(void *, void *(*)(const uint8_t *, size_t, const uint8_t *, size_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)), void (*)(void *, bool));\n";

pub fn app_http(ibc: Option<&[u8]>) -> bool {
    ibc.is_some_and(|bytes| exact_js_ibex::fetch_grants(bytes).is_ok_and(|lines| !lines.is_empty()))
}

mod products;
pub(crate) use products::build_preparing;
use products::{app_product, app_product_at};
pub use products::{
    build, build_app, build_app_from, build_image_field_probe, build_resident, build_resident_from,
    compile_app, compile_app_from, product_directory,
};
mod paths;
use paths::{cargo_home, list_fixtures, source_paths, SwiftFiles};
pub mod prebuilt;
mod publication;
mod scene_headers;
mod session_archive;
pub(crate) mod widgets;
use session_archive::SessionArchive;
pub(crate) mod share_target;
pub use share_target::check_handler as check_share_handler;
pub(crate) mod sharing;
mod swift_flags;
mod swift_hooks;
mod swift_link;
#[cfg(test)]
use launch_link_tests::plist;
pub use paths::{build_scroll_only_automation_seed, catalogue_archive, fold_sdk_source};
pub use publication::{build_app_with_launch_audit, outcome};
use publication::{development_sites, launch_link, worlds};
pub use scene_headers::scene_headers;
pub(crate) use swift_flags::swift_args;
use swift_flags::*;
pub(crate) use swift_hooks::bridge_events;
pub use swift_hooks::window_hooks::{emit_fold_hooks, SCROLL_EDGE_HOOKS};
pub use swift_hooks::{
    emit_image_loader_hooks, emit_row_raster_list_links, frame_layer_hook, scene_catalogue,
    standalone_search_hooks, text_input_hints, GESTURE_BRIDGE_C_HEADER, HEADER_SELECTION,
    TEXT_INPUT_ALIGNMENT, TEXT_INPUT_DIRECTION, TIER2_TEXT_C_HEADER, TRANSFORM_FRAME_VIEW_HOOK,
    WORKER_ENGINE_C_HEADER,
};
pub use swift_link::compile_macos_release;
pub mod resident;
pub mod seed_patches;
pub mod sounds;
mod vectors;
pub mod wakelock;

enum BuildAction<'a> {
    Compile,
    Link,
    LinkWithLaunchAudit(&'a Path),
    /// Link the product with a session archive of its own (LLP 1190 C8).
    LinkOwn(core_product::Own),
    LinkPath {
        core: bool,
        out: Option<&'a Path>,
    },
    LinkSimulatorApp,
    ModuleHost(&'a Path),
    /// Link that product again, with the host's launch mark compiled in.
    LinkObserved(core_product::Own),
    LinkOrigin,
    LinkOriginProbe(origin_product::Probe<'a>),
    #[cfg(test)]
    OriginLinkSeed {
        origin: bool,
        out: &'a Path,
        edit: &'a origin_product_tests::LinkEdit<'a>,
    },
    /// Report the Swift that a build would compile, and stop there.
    #[cfg(test)]
    ListSwift(core_product::Own, &'a mut prebuilt_reader_tests::Linked),
    LinkImageFieldProbe,
    LinkScrollOnlyAutomationSeed,
    RecordSwift {
        selection: &'a mut String,
        archive: Option<&'a Path>,
    },
    PrepareAndLink(fn(bool) -> Result<PathBuf>),
}

fn build_fix(platform: &str) -> [&str; 7] {
    let tool = "exact-apple-tool";
    ["cargo", "run", "-p", tool, "--", "build", platform]
}

fn build_at(
    options: Options,
    (app, source): (&str, &Path),
    transport: bool,
    unused: bool,
    resident: Option<(&str, &Path, &prebuilt::Recipe)>,
    action: BuildAction<'_>,
    selected_canvas: Option<&canvas::CanvasProduct>,
) -> Result<Option<Product>> {
    let compile_only = matches!(action, BuildAction::Compile);
    let mut own = core_product::Selected::for_build(&action, options.development);
    let probe = match action {
        BuildAction::LinkOriginProbe(source) => Some(source),
        _ => None,
    };
    let qualify_origin = matches!(action, BuildAction::LinkOrigin) || probe.is_some();
    #[cfg(test)]
    let qualify_origin =
        qualify_origin || matches!(action, BuildAction::OriginLinkSeed { origin: true, .. });
    let unpublished = compile_only || options.reference;
    let app_dir = match source.parent() {
        Some(dir) if dir.as_os_str().is_empty() => Path::new("."),
        Some(dir) => dir,
        None => return Err("app source needs a parent directory".into()),
    };
    let manifest = contract::Manifest::read(app_dir).map_err(Failure::check)?;
    let shared_host = resident.is_some() || options.reference || own.is_shared_host();
    let frame_health = swift_link::frame_health(&manifest, shared_host)?;
    let manifest_id = publication::manifest_id(&action, &manifest, options)?;
    own.select_watch_state(&action, &manifest)?;
    let versions = manifest_id
        .as_ref()
        .map(|_| exact_apple_stamp::plist::BundleOverrides::default().versions(&manifest))
        .transpose()
        .map_err(|error| Failure::check(error.message))?;
    let launch_link = launch_link(&manifest.json)?;
    let (app_worlds, contact_surfaces) = check_worlds(app_dir, &manifest.json)
        .map_err(|finding| Failure::Admission(vec![finding]))?;
    let default_world = app_worlds.keys().next().map_or("world", String::as_str);
    let Options {
        simulator,
        development,
        reference,
    } = options;
    let (platform, sdk_name, _) = catalogue::names(simulator);
    let flavor = if development {
        "development"
    } else {
        "release"
    };
    let admission::Admitted {
        compiled,
        origin,
        haptics,
        app_bytecode,
        share_code,
        standalone_drawers,
    } = admission::admit(
        &mut own,
        &action,
        admission::Request {
            source,
            app_dir,
            manifest: &manifest,
            options,
            platform,
            compile_only,
            qualify_origin,
            shared_host,
            resident,
            selected_canvas,
            app_worlds: &app_worlds,
        },
    )?;
    // Account apps dispatch through the door. Their view is never a Session pointer.
    // A shared host links both before it has seen an app's code.
    let live = resident.is_some_and(|(_, _, recipe)| recipe.live);
    let ibex_carrier = live || origin.is_none() && app_bytecode.is_some();
    let app_http = live || ibex_carrier && app_http(app_bytecode.as_deref());
    own.config.app_http = app_http;
    let (dedicated, mut session_archive) = own.select_session_archive(
        compiled.as_ref().map(|((plan, _), _, _)| plan),
        origin.is_some() || resident.is_some() || !standalone_drawers.is_empty(),
        ibex_carrier,
        development.then_some(app_dir),
    );
    if let Some(archive) = &mut session_archive {
        archive.app_http = app_http;
    }
    let archive_root = if unpublished || dedicated || session_archive.is_some() {
        root().join("target/skelios")
    } else if let BuildAction::PrepareAndLink(prebuild) = action {
        prebuild(simulator)?
    } else {
        catalogue::read(simulator)?
    };
    let app = if reference { "reference" } else { app };
    // The installed host has no simulator probe or its external clock object.
    let simulator_checks = own.simulator_checks(options);
    let observed = simulator_checks || own.observed;
    let engine = if origin.is_some() {
        "-origin"
    } else {
        own.suffix()
    };
    let name = probe.map_or_else(
        || format!("{platform}-{app}{engine}-{flavor}"),
        |probe| format!("{platform}-{app}{engine}-{flavor}-probe-{}", probe.name),
    );
    let matrix = compile_only.then(|| product_directory("compile-only"));
    let out = resident
        .map(|(_, out, _)| out.to_path_buf())
        .or_else(|| matrix.as_ref().map(|root| root.join(&name)))
        .or_else(|| match action {
            BuildAction::LinkPath { out, .. } => out.map(Path::to_owned),
            _ => None,
        })
        .unwrap_or_else(|| product_directory(&name));
    #[cfg(test)]
    let out = match &action {
        BuildAction::OriginLinkSeed { out, .. } => out.to_path_buf(),
        BuildAction::ListSwift(_, linked) => linked.out.path().to_path_buf(),
        _ => out,
    };
    let simulator_dev = simulator && development && !compile_only && resident.is_none();
    // A resident already owns its directory. Keep the generated include,
    // archive and bundle together until the release record is published.
    let output = resident
        .is_none()
        .then(|| publication::Output::claim(&out))
        .transpose()?;
    let (mut cache, mut jobs) = (matrix, None);
    let (names, bundle, executable, stage) = publication::ProductNames::prepare(
        &out,
        &manifest,
        shared_host,
        output.as_ref().filter(|_| simulator_dev),
    )?;
    let app_target = (resident.is_none() && !reference).then_some(&manifest);
    let (triple, minimum_os) = swift_link::deployment_target(simulator, app_target)?;
    let sdk = sdk_tool("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"]))?;
    let identifier = publication::identifier(
        manifest_id,
        (app, engine, flavor),
        resident.map(|(id, _, _)| id),
        probe.map(|p| p.name),
    );
    let resident = resident.map(|(_, _, recipe)| recipe);
    let is_resident = resident.is_some();
    let dynamic_core = own.is_dynamic_core();
    let reloadable = own.links_every_reader(is_resident);
    let mut flags = swift_link::SwiftFlags {
        scene_admission: is_resident,
        landmarks: reloadable,
        nav_chrome: is_resident,
        ..Default::default()
    };
    let (mut delivery_json, mut auth) = (None, None);
    own.config.clipboard_writer |=
        (dynamic_core && !own.module_host) || resident.is_some_and(|recipe| recipe.live);
    let mut typography = reloadable;
    let mut catalogue = String::new();
    let mut piece = "session";
    let mut selected_inputs = None;
    let mut native_hints = is_resident || !standalone_drawers.is_empty();
    let mut keyboard_host = false;
    let standalone_canvas = if standalone_drawers.is_empty() {
        None
    } else {
        let ((plan, _), _, _) = compiled.as_ref().expect("Canvas plan");
        Some(canvas::prepare(
            app_dir,
            &out,
            options,
            standalone_drawers,
            canvas::Host::Standalone {
                ibex_carrier,
                app_http,
            },
            false,
            plan,
        )?)
    };
    let canvas_product = selected_canvas.or(standalone_canvas.as_ref());
    let canvas = canvas_product.is_some();
    let canvas_config = canvas_product.map(|product| product.configuration);
    let canvas_field_events = canvas_config.is_some_and(|config| config.field_events);
    if let Some(canvas) = canvas_product {
        fs::write(
            bundle.join("canvas-drawers.json"),
            serde_json::to_vec(&canvas.drawers).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
    }
    let mut sources = vec![root().join("apple/swift/App.swift")];
    let mut launch_marks = false;
    let mut multiple_scenes = false;
    let audit_launch = match action {
        BuildAction::LinkWithLaunchAudit(source) => Some(source),
        _ => None,
    };
    let hooks = if let Some(((plan, map), bytes, vector_data)) = compiled {
        let vectors = vector_data.is_some();
        let vector_acceptance = vectors && development && app.starts_with("apple-vectors");
        if let Some(bytes) = vector_data {
            fs::write(bundle.join("vectors.bin"), bytes).map_err(|e| e.to_string())?;
            sources.push(root().join("apple/vectors/Host.swift"));
            sources.swift(vector_acceptance, "tool/tests/vectors/Checks");
        }
        let (images, control_hit, image_events) =
            own.image_readers(&plan, is_resident, canvas_config);
        flags.image_control_hit = control_hit;
        let mut hooks = swift_link::select_opt_in_hosts(
            &plan,
            app_dir,
            canvas,
            is_resident,
            dynamic_core,
            &mut sources,
            &own,
        )?;
        hooks.images = images;
        hooks.select_plan_readers(&plan, &own, simulator_checks);
        let accessibility_fixture = hooks.select_fixtures(app, options, is_resident);
        hooks.sdui = selection::sdui(&plan);
        own.config.file_picker = hooks.file_picker;
        own.config.file_cancel = hooks.file_cancel;
        own.config.slider_text = hooks.slider_text;
        own.config.bound_path = plan
            .nodes
            .iter()
            .enumerate()
            .any(|(i, _)| exact_vector::lower::has_bound_path(&plan, i as u32));
        own.config.date_picker = hooks.date_picker.any();
        own.config.sizing_titles = exact_core_plan::sizing_titles(&plan);
        let enabled = |test: fn(&exact_plan::Plan) -> bool| reloadable || test(&plan);
        sources.swift(hooks.visual_effects, "swift/NativeAppearance");
        sources.swift(hooks.snap, "swift/Snap");
        sources.swift(hooks.appearance_acceptance, "tool/tests/appearance/Checks");
        flags.landmarks |= selection::landmarks(&plan);
        let scheme = exact_core_link::plan_uses_set_scheme(&plan);
        flags.scene_admission =
            canvas || hooks.document_head || flags.landmarks || hooks.colour_scopes || scheme;
        sources.swift(hooks.colour_scopes, "swift/ColourScopes");
        sources.swift(hooks.document_head, "swift/Head");
        let mut owner = swift_hooks::owner_policy(&plan);
        paths::admit_hatches(&owner, &sdk)?;
        let fold_env = owner.select_geometry(&plan, is_resident, dynamic_core, canvas);
        owner.scroll_drag_start |= reloadable && !canvas && origin.is_none();
        owner.element_scroll = (owner.element_scroll || reloadable) && !canvas && origin.is_none();
        hooks.viewport =
            is_resident || selection::viewport(&plan) || fold_env || owner.scroll_geometry;
        let search = enabled(selection::uikit_search);
        own.config.bar_menus |= reloadable;
        own.config.arrangement = owner.arrangement || owner.route_bar;
        flags.nav_chrome |= (own.config.bar_menus && plan.router.is_some())
            || owner.route_bar
            || search
            || selection::uikit_navigation_chrome(&plan)
            || hooks.native_tab_bar
            || (owner.enabled && owner.insets.routed);
        sources.swift(hooks.hrefs, "controls/LinkFeedbackControl");
        sources.swift(hooks.hrefs, "swift/Href");
        sources.swift(hooks.viewport, "swift/Viewport");
        if fold_env {
            sources.push(root().join("apple/fold/FoldHost.swift"));
            let preferences = enabled(selection::viewport_preferences);
            sources.swift(preferences, "swift/ViewportPreferences");
            sources.push(fold_sdk_source(&sdk)?);
        }
        own.config.leading_titles =
            flags.nav_chrome && (reloadable || selection::leading_titles(&plan));
        sources.swift(own.config.leading_titles, "swift/LeadingTitle");
        sources.swift(hooks.tabs_acceptance, "tool/tests/navigation/Tabs");
        if hooks.navigation_acceptance {
            sources.group(
                "tool/tests/navigation",
                &["Checks", "LateScroll", "ModalRaceSupport"],
            );
            sources.swift(development, "tool/tests/navigation/SheetPicker");
        }
        let account_images = origin.as_ref().is_some_and(|o| o.account_images);
        let account = origin.as_ref().is_some_and(|o| o.account.is_some());
        let companion =
            !canvas && !(own.is_core() || dynamic_core || account) && (images || vectors);
        let dialogs =
            captured_inputs::DialogEntries::for_plan(&plan, canvas, reloadable, companion);
        (flags.dialog_commands, flags.back_guards) =
            dialogs.map_or((false, false), |dialog| (dialog.commands, dialog.guards));
        hooks.alerts |= flags.dialog_commands;
        hooks.accessibility |= hooks.alerts;
        let commands = sharing::select(&plan, canvas, origin.is_some(), reloadable)
            .map_err(|(_, message)| Failure::check(message))?;
        own.config.modal_blur = commands.link_modal_blur(flags.dialog_commands, &mut sources);
        own.config.share_html = commands.share_html;
        hooks.field = commands.field;
        keyboard_host = hooks.field || fold_env || hooks.native_views;
        hooks.padded_fields = hooks.field && enabled(selection::field_insets);
        hooks.spaced_fields = hooks.field && enabled(selection::spaced_field);
        let textarea = hooks.field && enabled(selection::textarea);
        hooks.field_decorations = own.config.field_decorations;
        hooks.decoration_checks =
            simulator && app == "field-decorations" && hooks.field_decorations;
        hooks.atom_checks = simulator && app == "inline-atoms" && own.config.inline_atoms;
        sources.swift(hooks.atom_checks, "tool/tests/fields/AtomChecks");
        hooks.field_atom_checks = simulator && app == "field-atoms" && hooks.field_atoms;
        sources.swift(hooks.field_atom_checks, "tool/tests/fields/FieldAtomChecks");
        hooks.growing_textarea = textarea && enabled(selection::growing_textarea);
        sources.swift(
            textarea && enabled(selection::textarea_dismissal),
            "swift/TextAreaDismissal",
        );
        hooks.field_selection = hooks.field && enabled(selection::field_selection);
        own.config.selection_events = hooks.field_selection;
        own.config.composition = hooks.field
            && captured_inputs::add_composition_sources(&mut sources, &plan, reloadable);
        own.config.field_length = origin.is_none() && enabled(selection::field_length);
        flags.field_policy = own.config.field_length || enabled(selection::field_policy);
        let shared_submit = reloadable && !canvas;
        let field_submit;
        if let Some(canvas) = canvas_config {
            flags.accessibility_hidden = canvas.accessibility_hidden;
            flags.status_announcements = canvas.status_announcements;
            flags.authored_inert = canvas.authored_inert;
            flags.prompt_fields = canvas.prompt_fields;
            field_submit = canvas.field_submit;
            flags.field_change = canvas.field_change;
            hooks.field_keys = canvas.field_keys;
            hooks.hover = canvas.hover;
        } else {
            flags.accessibility_hidden = dynamic_core || selection::accessibility_hidden(&plan);
            flags.status_announcements = dynamic_core || selection::status_announcements(&plan);
            flags.authored_inert = dynamic_core || prebuilt::authored_inert(&plan);
            flags.prompt_fields =
                hooks.alerts && hooks.field && (dynamic_core || selection::prompt_fields(&plan));
            field_submit = shared_submit || selection::field_submit(&plan);
            flags.field_change = reloadable || selection::field_handles(&plan, EventKind::Change);
        }
        let limited = reloadable || own.config.field_length;
        let field_input = limited || selection::field_handles(&plan, EventKind::Input);
        flags.field_input = field_input || flags.field_change || own.config.composition;
        hooks.select_gestures(&plan, &own, resident);
        own.config.gestures = hooks.gestures;
        let separator_keys = shared_submit || selection::separator_keys(&plan);
        sources.swift(separator_keys, "swift/Separator");
        let keys = hooks.field_keys || separator_keys;
        let media = hooks.video || own.config.playback.audio;
        let input_controls =
            hooks.slider || hooks.switch_control || hooks.file_picker || hooks.date_picker.any();
        hooks.press_detail = reloadable || plan.reads_mouse_record();
        own.config.press_detail = hooks.press_detail;
        let direct_input = hooks.press_detail
            || hooks.alerts
            || hooks.hrefs
            || hooks.hover
            || hooks.context_events
            || hooks.refresh
            || own.config.list_selection;
        let native_interactions =
            direct_input || keys || hooks.gesture_commits || search || own.config.composition;
        captured_inputs::add_event_sources(
            &mut sources,
            &plan,
            hooks.field && origin.is_none(),
            reloadable || canvas_field_events,
            native_interactions
                || hooks.field_selection
                || hooks.growing_textarea
                || canvas_field_events
                || hooks.native_views
                || image_events.any()
                || own.config.playback.audio_reports
                || own.config.playback.video_reports
                || input_controls,
        );
        let markdown = swift_hooks::markdown_source(&plan, textarea, reloadable);
        let main_thread_paint = hooks.box_shadow || hooks.motion || hooks.native_tab_bar;
        let main_thread_host = hooks.reads_native_rows()
            || own.config.list_selection
            || flags.scene_admission
            || flags.nav_chrome
            || flags.field_policy
            || media
            || image_events.any();
        let shortcuts = selection::shortcuts(&plan);
        native_hints |= main_thread_host
            || selection::uikit_native_hints(&plan, origin.is_none() || account)
            || markdown
            || reloadable
            || hooks.needs_native_hints(&plan)
            || own.config.hatches
            || (dedicated && !own.is_core() && (shortcuts || own.config.button_hints));
        // The native engine takes each header out of its page, and an observer selects it too.
        flags.nav_chrome |=
            (native_hints || own.config.geometry_observers) && selection::headers::presented(&plan);
        native_hints |= flags.nav_chrome;
        sources.swift(flags.nav_chrome, "swift/Chrome");
        native_hints = hooks.select_native_hints(native_hints, own.config.geometry_observers);
        own.config.shortcut_rows = !native_hints && shortcuts;
        sources.swift(hooks.alerts, "swift/Dialogs");
        sources.swift(hooks.alerts, "swift/AlertUpdate");
        hooks.dialog_access_fixture =
            hooks.alerts && simulator_checks && products::is_dialog_fixture(source);
        sources.swift(hooks.alerts_acceptance, "tool/tests/alerts/Checks");
        let paragraphs = enabled(selection::inline_paragraphs);
        typography |= paragraphs
            || selection::typography(&plan)
            || native_hints
            || (own.is_core() && images)
            || account_images;
        let every_row = is_resident || (canvas && hooks.alerts && flags.authored_inert);
        let ((mut header, mut registry), router) = if let Some(origin) = &origin {
            selection::swift_origin_registry(&origin.envelope)?
        } else {
            let lists = is_resident || selection::reports(&plan);
            prebuilt::registry(every_row, lists, &bytes)?
        };
        let navigation = router || dynamic_core;
        sources.swift(owner.samples_bands(), "swift/SessionChain");
        let reserved = owner.insets.reserved || owner.reloadable;
        sources.sdk_swift(reserved, "panes/ReservedRegions", &sdk)?;
        if owner.reports_owners() && navigation {
            sources.push(root().join("apple/swift/ContentOwners.swift"));
            sources.swift(owner.bar_width, "panes/AdjacentBar");
            sources.sdk_swift(owner.sidebar, "panes/TabSidebar", &sdk)?;
        }
        let mut delivery_header = String::new();
        delivery_json =
            delivery::prepare(app_dir, &mut delivery_header, &mut sources, &own.packages)?;
        own.config.delivery_check = delivery_json.is_some();
        if let Some((_, message)) = delivery::check_ios(&plan, || Ok(own.config.delivery_check)) {
            return Err(message.into());
        }
        multiple_scenes = publication::supports_multiple_scenes(&plan);
        let appearance = hooks.select_appearance(
            &plan,
            canvas || own.config.hatches || dynamic_core || main_thread_paint,
            &mut sources,
        );
        let plan_paints = selection::emits_paint(&plan);
        flags.box_paint = plan_paints || reloadable || hooks.notes_acceptance;
        flags.routed_paint = navigation && (reloadable || plan_paints);
        typography |= canvas;
        let text_styles = hooks.field || typography || selection::text_styles(&plan);
        (hooks.inline_controls, hooks.text_controls) =
            swift_link::text_sources(&mut sources, text_styles, typography, &plan, reloadable);
        let request_catalogue = is_resident || {
            let links = selection::required_links(&bytes)?;
            links.requests.is_some() || links.transport.is_some()
        };
        let reports = enabled(selection::reports);
        let scroll = reloadable || selection::native(&plan, "Scroll");
        if let Some(origin) = &origin {
            origin.check_view(text_styles, scroll || reports)?;
        }
        let clock = enabled(selection::clock);
        selected_inputs = if canvas {
            None
        } else if reloadable {
            Some(CapturedInputs::CLOCK_SHOWN)
        } else {
            captured_inputs::CapturedInputs::for_plan(
                &plan,
                clock,
                scroll || reports,
                companion,
                hooks.needs_shown_input(dialogs.is_some()),
            )
        };
        // Swift must pass a registry to every general archive, including a literal
        // whose manifest selects captured inputs. Resolve the archive before emitting it.
        catalogue = swift_hooks::scene_catalogue(
            vectors,
            flags.scene_admission,
            native_hints,
            typography,
            images,
        );
        piece = if companion && !is_resident && reports {
            "image_reports"
        } else if vectors && clock && companion {
            "vectors"
        } else if companion {
            swift(clock, "images", "images_shown")
        } else if selected_inputs.is_some() {
            if !clock {
                "shown"
            } else if typography
                && !native_hints
                && origin.is_none()
                && !(own.is_core() || own.is_dynamic_core())
            {
                "images"
            } else {
                "inputs"
            }
        } else if request_catalogue {
            "transport"
        } else if !dedicated && session_archive.is_none() && catalogue == "rust" {
            own.base_session(&plan)
        } else {
            "session"
        };
        own.register(
            &plan,
            Some(&map),
            navigation,
            images,
            native_hints,
            flags.scene_admission,
            &mut header,
            &mut registry,
        )?;
        let moves = reloadable || crate::selection::block_moves(&plan);
        swift_hooks::link_markdown(markdown, moves, &mut sources, &mut header);
        if paragraphs {
            registry += include_str!("../../swift/InlineParagraph.swift");
        }
        swift_link::select_system_bars(&mut sources, &plan, reloadable && native_hints);
        hooks = swift_hooks::SwiftHooks {
            owner,
            text_styles,
            row_recycle: reports,
            clock,
            worlds: !app_worlds.is_empty(),
            development,
            ibex_carrier,
            app_http,
            account_view: account,
            ..hooks
        };
        hooks.configure_window_hosts(
            &plan,
            navigation,
            navigation
                && canvas_product.is_none()
                && origin.is_none()
                && (selected_inputs.is_none() || own.is_core()),
            text_styles,
            development,
            dynamic_core,
        );
        let worker_engine = hooks.worker_engine_enabled(
            app_dir,
            own.is_core() && own.watch_state.is_none(),
            own.config.button_metrics,
            simulator,
        ) && !is_resident
            && origin.is_none()
            && !main_thread_host
            && !flags.nav_chrome
            && !owner.element_scroll
            && !canvas
            && !companion
            && !own.packages.selected()
            && !own.config.wakelock
            && !own.config.orientationlock
            && !commands.share
            && !commands.open_url
            && (!hooks.material || own.config.button_metrics)
            && !selection::native_hints(&plan)
            && !selection::requires_label_breaks(&plan)
            && dialogs.is_none()
            && selected_inputs.is_some();
        let measure = hooks.alerts && !canvas && origin.is_none() && !worker_engine;
        let sheet = measure && enabled(selection::dialog_sheet);
        let dialog_owner = sheet || measure && enabled(exact_apple_stamp::popovers::has_panel);
        sources.swift(dialog_owner, "swift/DialogOwner");
        own.config.sheet_return =
            sheet && enabled(|p| selection::has_node(p, exact_schema::NodeType::List));
        if own.config.sheet_return {
            header += "void *exact_clock_shown_list_anchor(void *, const ExactSceneTarget *);\n\
                       void exact_clock_shown_release_anchor(void *);\n\
                       bool exact_clock_shown_resolve_anchor(void *, const void *, ExactSceneTarget *, double *, bool *, bool *);\n";
            registry += include_str!("../../swift/SheetReturn.swift");
        }
        if dialog_owner || (owner.reports_owners() && navigation) {
            sources.push(root().join("apple/swift/ControllerSample.swift"));
            let opening = enabled(|p| {
                selection::style_reads(p, |_, _, value| {
                    selection::inset_readers::grouped_section_top(value)
                })
            });
            registry += &format!("\nlet readsFirstSectionTop = {opening}\n");
            sources.sdk_swift(opening, "swift/ControllerBar", &sdk)?;
            sources.swift(owner.samples_bands(), "swift/NativeChain");
        }
        if worker_engine {
            header += swift_hooks::WORKER_ENGINE_C_HEADER;
            sources.push(root().join("apple/worker/CoreTextMeasure.swift"));
        }
        if own.config.button_metrics {
            button_metrics::emit(
                &plan,
                worker_engine,
                &mut sources,
                &mut header,
                &mut registry,
            );
        }
        own.emit_wall_clock(session_archive, worker_engine, &mut header, &mut registry);
        registry += frame_health;
        own.emit_image_sizes(selected_inputs, worker_engine, &mut header, &mut registry);
        let captured_inputs = selected_inputs.filter(|_| origin.is_none());
        let captured = captured_inputs.is_some();
        let placement = list_placement::select(&plan, captured, is_resident, &mut sources)?;
        if let Some(selected) = captured_inputs {
            if !app_worlds.is_empty() {
                selected.emit_worlds(&mut header, &mut registry);
            }
            selected.emit(
                &mut header,
                &mut registry,
                captured_inputs::LinkSelection {
                    native: own.native_inputs(native_hints, worker_engine),
                    reports,
                    development,
                    inspect: simulator,
                    companion,
                    accessible: hooks.accessibility,
                    navigation,
                    back_history: hooks.back_history,
                    live_routes: hooks.live_routes(),
                    dialog_owner,
                    core_in_app: navigation && own.is_core(),
                    styled: text_styles,
                    worker: worker_engine,
                },
            );
            if hooks.resizable_split() {
                let prefix = CapturedInputs::session_prefix(Some(selected), false);
                header +=
                    &format!("int32_t {prefix}set_split_width(void *, uint32_t, uint32_t);\n");
                registry +=
                    &format!("let exact_session_set_split_width = {prefix}set_split_width\n");
            }
            if placement {
                list_placement::emit(selected, companion, &mut header, &mut registry);
            }
        }
        sources.swift(
            flags.authored_inert && !hooks.accessibility,
            "accessibility/Accessibility",
        );
        if hooks.test_identifiers {
            if origin.is_some() {
                origin_product::identifiers(&mut header, &mut registry);
            } else if let Some(selected) = selected_inputs {
                selected.emit_identifiers(&mut header, &mut registry, worker_engine);
            }
        }
        let mut create = match (is_resident, selected_inputs, text_styles) {
            (true, _, true) => "exact_host_styled_session".to_owned(),
            (true, _, false) => "exact_host_session".to_owned(),
            (false, Some(_), _) => {
                let prefix = CapturedInputs::publisher(companion);
                let style = if text_styles { "_styled" } else { "" };
                let scroll = if scroll || reports { "_inputs" } else { "" };
                format!("{prefix}create{style}{scroll}")
            }
            (false, None, true) => "exact_session_create_styled".to_owned(),
            (false, None, false) => "exact_session_create".to_owned(),
        };
        let origin_prefix = origin.as_ref().map(origin::Origin::view_prefix);
        if let Some(prefix) = origin_prefix.filter(|_| native_interactions) {
            origin::native_entries(prefix, &mut header, &mut registry);
        }
        if let Some(mut dialogs) = dialogs {
            dialogs.prefix = origin_prefix.unwrap_or(dialogs.prefix);
            dialogs.emit(&mut create, &mut header, &mut registry, is_resident);
        }
        sources.swift(
            hooks.captured_input_acceptance,
            "tool/tests/list/CapturedChecks",
        );
        if hooks.list_acceptance {
            sources.push(root().join("apple/tool/tests/list/ListChecks.swift"));
            fs::write(bundle.join("fixtures.json"), list_fixtures(app_dir)?)
                .map_err(|e| e.to_string())?;
        }
        hooks.image_acceptance =
            images && development && matches!(app, "apple-images" | "apple-image-mount");
        sources.swift(hooks.image_acceptance, "tool/tests/images/ProductChecks");
        if account_images {
            header += "bool exact_account_view_image_sizes(void *, const ExactSceneNaturalImageSize *, size_t, const uint8_t *, size_t);\n";
            registry += core_product::CORE_IMAGE_SHIMS;
            registry += "let exact_images_sizes = exact_account_view_image_sizes\n";
        }
        if companion {
            let (image_header, image_swift) = images::image_api(flags.scene_admission)?;
            header += &image_header;
            registry += &image_swift;
        }
        sources.swift(images || media, "image-pipeline/ExactAppFiles");
        if images {
            images::attach_sources(&mut sources, image_events.any());
        }
        let (measure_type, measure) = swift_hooks::measurement(text_styles);
        if !is_resident && captured && !worker_engine {
            header += &format!(
                "void *{create}(const uint8_t *, size_t, uint64_t, float, float, float, {measure_type}, void *);\n"
            );
        }
        match canvas_config {
            Some(canvas) => canvas.emit_clock(&mut header, &mut registry),
            None if origin.is_some() => {
                origin_product::startup(
                    &mut header,
                    &mut registry,
                    &mut sources,
                    simulator,
                    clock,
                    probe,
                    origin.as_ref().and_then(|origin| origin.account.as_deref()),
                );
            }
            None if worker_engine => {
                registry += "func createAppSession(_ b: UnsafePointer<UInt8>?, _ n: Int, _ id: UInt64, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { ";
                if own.config.grouped_rows {
                    registry += "_ = groupedSeparatorEnd; ";
                }
                registry += "return exact_worker_create_styled_ctx_inputs(b, n, id, w, h, font, createWorkerCoreTextContext, dropWorkerCoreTextContext, measureWorkerCoreText, appLinks(openAtCreation)) }\n";
            }
            None => registry += &swift_hooks::create_app_session(&create, measure, is_resident),
        }
        hooks.heading = navigation || selection::heading(&plan);
        let has_buttons = hooks.button || selection::native(&plan, "Pressable");
        let has_controls = hooks.inline_controls || hooks.text_controls || hooks.control_label;
        hooks.scroll_touch = scroll && (has_buttons || hooks.hrefs || has_controls);
        if has_buttons && !hooks.accessibility {
            registry += "@inline(__always) func hasButtonCaptions(_: Snapshot) -> Bool { true }\n";
        }
        if reports {
            sources.group("swift", &["Reports", "RowRecycle"]);
        }
        sources.swift(clock, "swift/Wake");
        sources.swift(
            hooks.button
                || hooks.field
                || hooks.select_control
                || hooks.colour_scopes
                || hooks.hrefs
                || hooks.window_tint,
            "swift/Control",
        );
        sources.swift(hooks.button, "swift/ButtonCaption");
        sources.swift(hooks.button, "swift/Button");
        sharing::emit(
            selected_inputs,
            sharing::Commands {
                origin: origin_prefix.filter(|_| account),
                companion,
                reveal: owner.element_scroll,
                scheme: (scheme || reloadable) && !canvas && origin.is_none(),
                ..commands
            },
            &mut sources,
            &mut header,
            &mut registry,
        );
        if hooks.field {
            sources.swift(own.config.field_length, "controls/FieldLength");
            captured_inputs::emit_field_entries(
                &mut sources,
                &mut header,
                &mut registry,
                captured_inputs::FieldEntries {
                    origin: origin_prefix,
                    canvas,
                    selected: selected_inputs,
                    companion,
                    submit: field_submit,
                    next: enabled(selection::next_on_pad),
                    prompt_return: hooks.alerts
                        && hooks.alert_default
                        && (reloadable || flags.prompt_fields),
                    completion: enabled(selection::field_completion),
                    image_queue_probe: simulator
                        && matches!(action, BuildAction::LinkImageFieldProbe),
                    commands: commands.field_drain,
                    autofocus: enabled(selection::autofocus),
                    secure: canvas_config.map_or_else(
                        || reloadable || selection::secure_field_text(&plan),
                        |product| product.secure_field,
                    ),
                    shown: captured_inputs.is_some_and(|s| s.shown) || canvas_field_events,
                },
            );
        }
        emit_installers(
            &mut header,
            &mut registry,
            swift(canvas, "exact_canvas_", CapturedInputs::publisher(false)),
            is_resident && !canvas,
            [
                flags.field_policy,
                field_submit,
                keys,
                hooks.hover,
                hooks.gesture_commits && !account,
            ],
        );
        hooks.fields_acceptance =
            development && matches!(app, "apple-fields" | "phase-field-composition");
        sources.swift(hooks.field_keys, "keyboard/FieldKeys");
        sources.swift(hooks.hover, "swift/Hover");
        let character = reloadable || plan.names_character();
        swift_link::context_sources(&mut sources, &hooks, character, own.is_tier2());
        sources.swift(hooks.fields_acceptance, "tool/tests/fields/Checks");
        sources.swift(hooks.scroll_touch, "swift/ScrollTouch");
        sources.swift(hooks.scroll_touch && hooks.button, "swift/ScrollButton");
        sources.swift(hooks.group_opacity, "shadow/GroupOpacity");
        sources.swift(hooks.group_opacity && hooks.motion, "motion/GroupedMotion");
        sources.swift(hooks.heading, "swift/Heading");
        hooks.accessibility_acceptance =
            hooks.accessibility && development && (accessibility_fixture || is_resident && !canvas);
        if hooks.accessibility {
            let accessibility = swift(
                images,
                exact_scene_images::ACCESSIBILITY_SWIFT,
                exact_scene::ACCESSIBILITY_SWIFT,
            );
            let file = out.join("SceneAccessibility.swift");
            fs::write(&file, accessibility).map_err(|e| e.to_string())?;
            sources.push(file);
            sources.push(root().join("apple/accessibility/Accessibility.swift"));
            let default_focus = enabled(exact_core_plan::default_focus);
            sources.swift(default_focus, "accessibility/DefaultFocus");
            if hooks.accessibility_acceptance {
                sources.group("tool/tests/accessibility", &["Checks", "Reference", "Tree"]);
            }
        }
        sources.swift(
            hooks.image_accessibility_acceptance,
            "tool/tests/images/MixedChecks",
        );
        sources.swift(
            hooks.gestures || hooks.layout_pan.is_some() || flags.back_guards || hooks.snap,
            "swift/GestureScroll",
        );
        hooks.attach_optional_bridges(
            app_dir,
            simulator,
            &plan,
            reloadable || own.config.delivery_check || origin.is_some(),
            &mut header,
            &mut sources,
        );
        own.config.ibex_carrier = ibex_carrier;
        header += &delivery_header;
        own.select_plan_updates(
            own.config.delivery_check || is_resident,
            app_bytecode.as_deref(),
        );
        auth = auth::prepare(&manifest, &mut header, &mut sources)?;
        sources.swift(hooks.test_identifiers, "accessibility/TestIdentifiers");
        let ordinary_resident = resident.is_some_and(|recipe| !recipe.kind.draws());
        hooks = swift_hooks::SwiftHooks {
            appearance,
            typography,
            field_input: flags.field_input || resident.is_some_and(|recipe| recipe.kind.draws()),
            textarea,
            markdown,
            vectors,
            image_companion: companion,
            image_events,
            app_modules: own.packages.calls,
            background_calls: own.packages.background_calls,
            scene_content: navigation || hooks.alerts,
            scroll_only_automation_seed: matches!(
                action,
                BuildAction::LinkScrollOnlyAutomationSeed
            ),
            worker_engine,
            scroll,
            fold_env,
            captured_shown: ordinary_resident || captured_inputs.is_some_and(|s| s.shown),
            captured_clock: ordinary_resident
                || canvas_config.is_some_and(|c| c.clock)
                || captured_inputs.is_some_and(|s| s.clock),
            world_selector: world_surface_selector(&plan, default_world),
            contact_surfaces: contact_surfaces.clone(),
            canvas_field_events,
            observation: simulator_checks || hooks.notes_acceptance,
            simulator_nav_walk: simulator_checks && navigation && !is_resident,
            vector_acceptance,
            canvas_acceptance: canvas_product.is_some_and(|product| simulator && product.fixture),
            tier2_stress_lab: own.has_tier2_stress_lab(),
            delivery: delivery::hooks(&delivery_json, &origin, probe),
            auth: auth.as_deref().map(auth::hooks),
            ..hooks
        };
        hooks.prepare_background(&identifier, &manifest, &plan, app_bytecode.as_deref())?;
        hooks.select_image_readers(&plan, reloadable);
        hooks.select_editors(search && origin.is_none(), keyboard_host, &mut sources);
        let chrome = flags.nav_chrome;
        let menus = own.config.bar_menus && hooks.alerts;
        let popover = [exact_schema::PropId::ContextPopover];
        let contexts = hooks.hrefs && (reloadable || selection::native_property(&plan, &popover));
        hooks.select_chrome_extras(chrome, &plan, reloadable, &mut sources);
        own.config.header_default = hooks.header_default;
        hooks.select_menus(&mut registry, &mut sources, chrome, menus, contexts);
        hooks.select_list_paint(&plan, dynamic_core || ordinary_resident, &mut sources);
        if own.packages.push_notifications() {
            let environment = swift(simulator || development, "sandbox", "production");
            registry += &format!("let exactPushEnvironment = {environment:?}\n");
            sources.push(root().join("modules/packages/notifications/swift/PushDelegate.swift"));
        }
        hooks.emit(&mut registry);
        own.link_watch_state(&mut registry, &mut sources);
        let haptic_commands = own.select_haptic_commands(&plan, &hooks);
        let prefix = haptics::action_prefix(origin.as_ref(), selected_inputs, worker_engine);
        if own.config.delivery_check {
            delivery::link_checks(prefix, &mut header, &mut registry);
        }
        hooks.select_foreground_blur(&plan, reloadable, &mut registry, &mut sources);
        if own.config.clipboard_writer {
            clipboard::link(prefix, &mut header, &mut registry, &mut sources);
        }
        own.link_intersections(&mut registry, worker_engine);
        own.link_screen_requests(prefix, &mut header, &mut registry, &mut sources)?;
        own.link_sounds(
            prefix,
            &plan,
            &manifest.json,
            &mut header,
            &mut registry,
            &mut sources,
        );
        let press_feedback = haptics::link_press(&plan, reloadable, &mut registry, &mut sources);
        haptics.link(
            haptic_commands.then_some(prefix),
            press_feedback || hooks.gestures || !app_worlds.is_empty(),
            &mut header,
            &mut registry,
            &mut sources,
        );
        let transport = account_origin::transport(transport, origin.as_ref());
        let launch_transport = transport::should_link(transport, reloadable, &plan);
        launch_marks = development && launch_transport;
        registry += &swift_hooks::launch_hooks(
            launch_marks,
            audit_launch.is_some(),
            launch_transport,
            origin.as_ref().is_some_and(|o| o.account.is_none()) && simulator_checks,
            simulator_checks,
        );
        if let Some(target) = app_target {
            share_target::link(&target.json, &identifier, &mut registry, &mut sources);
            if let Some(entry) = crate::admit::fresh_entry(&plan, &target.json)? {
                registry += &format!(
                    "func freshWindowLocation(_: ScreenController) -> String {{ {entry:?} }}\n"
                );
            }
        }
        fs::write(out.join("Links.h"), header).map_err(|e| e.to_string())?;
        fs::write(out.join("Links.swift"), registry).map_err(|e| e.to_string())?;
        sources.push(out.join("Links.swift"));
        if development {
            fs::write(
                bundle.join("hello.sites"),
                development_sites(&map, &bytes, origin.as_ref())?,
            )
            .map_err(|e| e.to_string())?;
            if is_resident {
                fs::write(
                    bundle.join("hello.selections"),
                    map.selection_table(&bytes, app_dir)?,
                )
                .map_err(|e| e.to_string())?;
            }
        }
        images::refresh_assets(
            &bundle,
            app_dir,
            &map,
            images
                || canvas
                || media
                || own.config.sounds
                || !hooks.app_fonts.is_empty()
                || selection::drag_assets(&plan),
        )?;
        haptics.stage(&bundle)?;
        publication::stage_font_stacks(&bundle, &plan)?;
        delivery::stage_bundle_assets(
            &bundle,
            delivery_json.as_deref(),
            origin.as_ref(),
            &bytes,
            app_bytecode.as_deref(),
        )?;
        if app == "notes" {
            fs::write(bundle.join("fixtures.json"), "[]").map_err(|e| e.to_string())?;
        }
        let (scene_h, scene_swift) = own.scene_headers(
            flags.scene_admission,
            vectors,
            native_hints,
            typography,
            images || companion,
        );
        fs::write(out.join("Scene.h"), scene_h).map_err(|e| e.to_string())?;
        for (selected, name, text) in [
            (own.is_tier2(), "ExglWire.swift", EXGL_SWIFT),
            (hooks.box_shadow, "ShadowWire.swift", SHADOW_SWIFT),
            (hooks.motion, "MotionWire.swift", MOTION_SWIFT),
            (true, "Scene.swift", scene_swift),
        ] {
            if selected {
                let file = out.join(name);
                fs::write(&file, text).map_err(|e| e.to_string())?;
                sources.push(file);
            }
        }
        let appliers = ["Applier", "ApplierTake", "ApplierApply", "Snapshot"];
        sources.group("swift", &appliers);
        sources.push(root().join("apple/scene/SceneReads.swift"));
        if simulator_dev && own.packages.selected() && !own.packages.can_reuse_host() && !hooks.sdui
        {
            cache = out.parent().map(Path::to_owned);
            jobs = own.packages.simulator_jobs(&out, &manifest.id)?;
        }
        #[cfg(test)]
        if let BuildAction::ListSwift(_, linked) = action {
            hooks.attach_window_sources(&mut sources);
            own.mark(&mut sources);
            linked.record(&sources, &hooks, &flags, &own)?;
            return Ok(None);
        }
        if launch_transport {
            let carrier_prefix = if worker_engine {
                Some("exact_worker_")
            } else {
                selected_inputs.map(captured_inputs::CapturedInputs::prefix)
            };
            transport::select(
                cache.as_deref().unwrap_or(&out),
                jobs.as_ref().map_or(&out, |j| &j.transport),
                &sdk,
                &triple,
                development,
                carrier_prefix,
                &mut sources,
            )?;
        }
        hooks.attach_window_sources(&mut sources);
        hooks
    } else {
        sources.push(root().join("apple/swift/Reference.swift"));
        swift_hooks::SwiftHooks {
            typography,
            native_hints,
            document_head: is_resident,
            colour_scopes: is_resident,
            alerts: is_resident,
            visual_effects: is_resident,
            snap: is_resident,
            hrefs: is_resident,
            viewport: is_resident,
            ..Default::default()
        }
    };
    publication::add_launch_sources(&mut sources, &out, options, launch_marks, audit_launch)?;
    let result = swift_link::compile_and_link(
        &swift_link::SwiftLinkInputs {
            share_code: share_code.as_ref(),
            flags,
            shared_host,
            manifest: &manifest,
            app,
            app_dir,
            out: &out,
            bundle: &bundle,
            executable: &executable,
            names: &names,
            identifier: &identifier,
            versions,
            sdk_name,
            sdk: &sdk,
            triple: &triple,
            minimum_os: &minimum_os,
            swift_cache_root: cache.as_deref().unwrap_or(&out),
            combined_simulator: simulator_dev && cache.is_some(),
            jobs: jobs.as_ref(),
            archive_root: &archive_root,
            options,
            platform,
            flavor,
            compile_only,
            unused,
            observed,
            launch_marks,
            launch_link,
            multiple_scenes,
            resident,
            canvas_product,
            origin: origin.as_ref(),
            probe,
            selected_inputs,
            app_worlds: &app_worlds,
            two_contacts: !contact_surfaces.is_empty(),
            delivery_json: delivery_json.as_deref(),
            auth: auth.as_deref(),
            own: &own,
            hooks,
            keyboard_host,
            session_archive,
            catalogue: &catalogue,
            piece,
        },
        sources,
        action,
    )?;
    if let (Some(stage), Some(_)) = (stage, &result) {
        let record = stage.path().join("product.json");
        exact_native_cache::publish(stage, &[(&bundle, &out), (&record, &out)], None, |_| Ok(()))?;
    }
    Ok(result)
}

#[path = "../../transport/build.rs"]
mod transport;
pub use transport::{byte_specimens, carrier_bindings};

#[cfg(test)]
#[path = "launch_link_tests.rs"]
mod launch_link_tests;

#[cfg(test)]
mod origin_tests;

#[cfg(test)]
mod origin_product_tests;

#[cfg(test)]
mod prebuilt_reader_tests;
