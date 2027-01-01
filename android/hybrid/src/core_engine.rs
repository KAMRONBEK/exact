//! Incremental core session for Android products and hostless tests.
use exact_core_engine::HostInputs;
use exact_core_plan::vocab::{NodeType, PropId};
use exact_core_plan::{native_tables, StyleColumn};
use exact_engine_api::{StyledPlatform, Viewport};
#[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
use exact_plan::input::IntoPlan;
use exact_plan::input::{PlanInput, PlanRef};
#[cfg(not(exact_core_product))]
use exact_plan::Plan;

// The linked keyframes name `alloc::borrow::Cow`.
#[cfg(all(
    exact_core_product,
    any(exact_android_keyframes, exact_exit_motion, exact_box_transforms)
))]
extern crate alloc;

#[cfg(all(exact_core_product, not(exact_core_dynamic)))]
const LINKS: exact_core_plan::Links = include!(env!("EXACT_CORE_LINKS"));
#[cfg(all(exact_core_product, exact_core_dynamic))]
const LINKS: exact_core_plan::Links = exact_core_link::ANDROID_STYLES;

#[cfg(all(exact_native, exact_core_product))]
pub(crate) const SNAP: bool = matches!(LINKS.native, Some(tables) if tables.snap.is_some());
#[cfg(all(exact_native, not(exact_core_product)))]
pub(crate) const SNAP: bool = true;

// A role requires a property word. A projected tab bar also needs tab routes.
#[cfg(all(exact_native, exact_core_product))]
pub(crate) const TABS: bool = LINKS.property_mask & exact_core_plan::TABS != 0;
#[cfg(all(exact_native, not(exact_core_product)))]
pub(crate) const TABS: bool = true;

#[cfg(all(exact_native, exact_core_product))]
pub(crate) const CHOICES: bool = LINKS.property_mask & exact_core_plan::PROPERTY_WORDS != 0;
#[cfg(all(exact_native, not(exact_core_product)))]
pub(crate) const CHOICES: bool = true;

#[cfg(exact_core_product)]
pub(crate) type CoreEngine = exact_core_engine::CoreEngine<
    { LINKS.data.is_some() },
    { exact_core_engine::edits(&LINKS) },
    { exact_core_engine::routes(&LINKS) },
    { LINKS.selection() },
>;

#[cfg(not(exact_core_product))]
pub(crate) type CoreEngine = exact_core_engine::CoreEngine;

/// Fail closed (`P13`) when a non-product build lacks the dynamic-colour or colour-scope
/// feature flags required by `plan`.
#[cfg(not(exact_core_product))]
pub fn check_colour_boot_admission(
    plan: &Plan,
    has_dynamic_colours: bool,
    has_colour_scopes: bool,
) -> Result<(), String> {
    if !has_dynamic_colours && exact_core_link::plan_uses_android_palette(plan) {
        return Err(
            "Android colour roles, accent-color, button faces, progress, toggles, sliders and pull to refresh require --cfg exact_dynamic_colours on android/hybrid"
                .into(),
        );
    }
    if !has_colour_scopes
        && (exact_core_link::plan_uses_accent_color(plan)
            || exact_core_link::plan_uses_color_scheme(plan))
    {
        return Err(
            "plan uses accent-color or color-scheme scopes, which requires --cfg exact_native --cfg exact_scene_admission on android/hybrid"
                .into(),
        );
    }
    Ok(())
}

#[cfg(all(target_os = "android", not(exact_no_markdown)))]
#[no_mangle]
pub static EXACT_MARKDOWN: u8 = 1;

/// The core engine below a collection, for code that is generic over the engine.
pub(crate) fn core(engine: &mut CoreEngine) -> &mut CoreEngine {
    engine
}

pub(crate) fn decode(bytes: &[u8]) -> Result<PlanInput, String> {
    decode_with_markdown(bytes, !cfg!(exact_no_markdown))
}

pub(crate) fn decode_with_markdown(bytes: &[u8], markdown: bool) -> Result<PlanInput, String> {
    #[cfg(exact_core_product)]
    let decode =
        PlanInput::decode_product::<{ LINKS.admitted_tables_mask() }, { LINKS.paged_code() }>;
    #[cfg(not(exact_core_product))]
    let decode = PlanInput::decode_product::<{ exact_plan::table_id::ALL_MASK }, false>;
    let input = decode(bytes).map_err(|e| e.to_string())?;
    #[cfg(not(exact_core_product))]
    let input = input.for_page_target("android")?;
    if !markdown && native_tables::node_has(input.plan(), NodeType::Text, PropId::Markup) {
        return Err("Rebuild the Android host with Markdown for this plan.".into());
    }
    Ok(input)
}

pub(crate) fn boot_with_plan(
    bytes: &[u8],
    session_id: u64,
    platform: Box<dyn StyledPlatform>,
    viewport: Viewport,
) -> Result<(CoreEngine, PlanRef), String> {
    let input = decode(bytes)?;
    let engine = from_plan(&input, session_id, platform, viewport)?;
    Ok((engine, input.plan().clone()))
}

#[cfg(all(exact_vectors, not(exact_core_product)))]
fn binds_unlinked_shapes(plan: &Plan) -> bool {
    !cfg!(exact_bound_shapes) && exact_vector::lower::binds_shapes(plan)
        || !cfg!(exact_bound_dashes)
            && exact_vector::has_live_dashes(plan, exact_vector::Catalogue::Android)
        || !cfg!(exact_vector_loops)
            && exact_vector::has_loops(plan, exact_vector::Catalogue::Android)
}

#[cfg(not(any(exact_vectors, exact_core_product)))]
fn binds_unlinked_shapes(_plan: &Plan) -> bool {
    false
}

// Product links handle admission. Check the same presenters for dynamic plans.
#[cfg(not(exact_core_product))]
fn check_presenters(plan: &Plan) -> Result<(), String> {
    use exact_core_link as link;
    use exact_core_plan::{
        native_tables, needs_date_picker, open_url_required, presentation, share_required,
        show_file_required, vocab::StyleId,
    };
    if exact_core_plan::visibility::declared(plan) || exact_core_plan::visibility::fades(plan) {
        if let Some(issue) = link::android_presenter_refusals(plan)
            .find(|r| r.key.starts_with("host.android.visibility"))
        {
            return Err(format!("{} {}", issue.message, issue.repair));
        }
    }
    let native = cfg!(exact_native);
    let reason = if !cfg!(exact_android_open_url) && open_url_required(plan) {
        "Android openURL requires --cfg exact_android_open_url"
    } else if !cfg!(exact_android_share) && share_required(plan) {
        "Android share requires --cfg exact_android_open_url --cfg exact_android_share"
    } else if !cfg!(all(exact_android_open_url, exact_show_file)) && show_file_required(plan) {
        "Android showFile requires --cfg exact_android_open_url --cfg exact_show_file"
    } else if !cfg!(exact_android_haptics) && exact_core_plan::haptic_commands_required(plan) {
        "Android haptic requires --cfg exact_android_haptics"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_sounds)
        && exact_core_plan::sounds_required(plan)
    {
        "Android playSound requires --cfg exact_sounds"
    } else if !cfg!(exact_canvas_images) && link::plan_uses_images(plan) {
        "node.Image requires --cfg exact_canvas_images on Android"
    } else if cfg!(exact_canvas_images) && !native && link::plan_uses_image_events(plan) {
        "Android image handlers require --cfg exact_native"
    } else if !(native && cfg!(exact_android_frames)) && link::reader::selected(plan) {
        "Rebuild the Android host with --cfg exact_android_frames for iframe"
    } else if !cfg!(exact_video) && link::plan_uses_video(plan) {
        "Android node.Video requires --cfg exact_video"
    } else if !cfg!(exact_audio) && native_tables::uses_audio(plan) {
        "Android node.Audio requires --cfg exact_audio"
    } else if !(native && cfg!(exact_audio_reports)) && native_tables::uses_player_events(plan) {
        "Android video and audio handlers require --cfg exact_native --cfg exact_audio_reports"
    } else if !cfg!(exact_video_alpha) && native_tables::stacked_video(plan) {
        "alpha on a video requires --cfg exact_video_alpha"
    } else if !cfg!(exact_video_start) && native_tables::video_start(plan) {
        "-exact-video-start requires --cfg exact_video_start"
    } else if !cfg!(exact_video_cuts) && native_tables::video_cuts(plan) {
        "-exact-video-cuts requires --cfg exact_video_cuts"
    } else if !cfg!(exact_video_part) && native_tables::video_parts(plan).next().is_some() {
        "startTime and endTime require --cfg exact_video_part"
    } else if !cfg!(all(exact_canvas_images, exact_video_poster))
        && native_tables::video_poster(plan)
    {
        "poster requires --cfg exact_canvas_images --cfg exact_video_poster"
    } else if !cfg!(exact_media_seek) && exact_core_plan::uses_media_seek(plan) {
        "fastSeek and currentTime on an audio require --cfg exact_media_seek"
    } else if !cfg!(exact_video_picture) && native_tables::android_picture(plan) {
        "picture in picture requires --cfg exact_video_picture"
    } else if cfg!(target_os = "android") && !cfg!(exact_source_pictures) && plan.has_pictures() {
        "a source that answers an Image requires --cfg exact_source_pictures"
    } else if !cfg!(exact_motion_transaction) && exact_core_plan::uses_motion_transaction(plan) {
        "motion requires --cfg exact_motion_transaction"
    } else if !(native && cfg!(exact_motion_results)) && exact_core_plan::uses_motion_results(plan)
    {
        "motion with then= requires --cfg exact_native --cfg exact_motion_results"
    } else if !(native && cfg!(exact_select_control)) && link::plan_uses_select(plan) {
        "select requires --cfg exact_native --cfg exact_select_control"
    } else if !(native && cfg!(exact_android_toggles)) && exact_core_plan::needs_toggle(plan) {
        "a checkbox or switch requires --cfg exact_native --cfg exact_android_toggles"
    } else if !(native && cfg!(any(exact_hint_size, not(target_os = "android"))))
        && native_tables::android_hint_paint(plan)
    {
        "a placeholder size or list requires --cfg exact_native --cfg exact_hint_size"
    } else if !(native && cfg!(exact_android_slider)) && exact_core_plan::needs_slider(plan) {
        "a range input requires --cfg exact_native --cfg exact_android_slider"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_pull_refresh)
        && link::plan_uses_refresh(plan)
    {
        "refresh and refreshing require --cfg exact_pull_refresh"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_own_spinbutton))
        && exact_core_plan::own_spinbutton(plan)
    {
        "a spinbutton requires --cfg exact_native --cfg exact_own_spinbutton"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_android_selection)
        && exact_core_plan::uses_text_selection(plan)
    {
        "user-select=\"text\" requires --cfg exact_android_selection"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_android_groups)
        && exact_core_plan::uses_selection_group(plan, false)
    {
        "user-select on a container requires --cfg exact_android_groups"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_selection_events)
        && exact_core_plan::selection_events(plan)
    {
        "selectionchange requires --cfg exact_selection_events"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_context_events)
        && link::plan_uses_context_menus(plan)
    {
        "contextmenu and contextPopover require --cfg exact_context_events"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_pointer_events))
        && link::android_pointer_events(plan)
    {
        "pointer events require --cfg exact_native --cfg exact_pointer_events"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_access_actions))
        && exact_core_plan::access_actions(plan)
    {
        "aria-actions requires --cfg exact_native --cfg exact_access_actions"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_access_sets))
        && exact_core_plan::access_sets(plan)
    {
        "A table and an app's own list box, tree or grid require --cfg exact_native --cfg exact_access_sets"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_access_options))
        && exact_core_plan::button_value(plan)
    {
        "-exact-accessibility-value requires --cfg exact_native --cfg exact_access_options"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_advisory))
        && exact_core_plan::descriptions(plan)
    {
        "aria-description requires --cfg exact_native --cfg exact_advisory"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_interest))
        && exact_core_plan::interest_hints(plan)
    {
        "interestfor requires --cfg exact_native --cfg exact_interest"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_android_shortcuts))
        && exact_core_plan::key_shortcuts(plan)
    {
        "aria-keyshortcuts requires --cfg exact_native --cfg exact_android_shortcuts"
    } else if !(native && cfg!(exact_date_input)) && needs_date_picker(plan) {
        "date and time inputs require --cfg exact_native --cfg exact_date_input"
    } else if !(native && cfg!(exact_android_file_drops)) && exact_core_plan::needs_file_drops(plan)
    {
        "file drops require --cfg exact_native --cfg exact_android_file_drops"
    } else if !(native && cfg!(all(exact_file_input, exact_file_cancel, exact_file_error)))
        && exact_core_plan::needs_file_picker(plan)
    {
        "a file input requires --cfg exact_native --cfg exact_file_input --cfg exact_file_cancel --cfg exact_file_error"
    } else if !cfg!(exact_file_folders) && exact_core_plan::folder_input(plan) {
        "webkitdirectory requires --cfg exact_file_folders"
    } else if !(native && cfg!(exact_show_picker)) && exact_core_plan::uses_show_picker(plan) {
        "showPicker requires --cfg exact_native --cfg exact_show_picker"
    } else if let Err(error) = link::check_android_commands(
        plan,
        cfg!(exact_field_commands),
        cfg!(exact_set_range_text),
        cfg!(exact_list_reveals),
        native && cfg!(exact_canvas_capture),
    ) {
        error
    } else if !(native && cfg!(exact_key_routes)) && link::android_key_routes(plan) {
        "keydown, keyup or keycapture for a field, canvas, box or keyboard group requires --cfg exact_native --cfg exact_key_routes"
    } else if !cfg!(exact_dialogs)
        && (link::plan_uses_dialogs(plan) || link::plan_uses_route_sheets(plan))
    {
        "Android dialogs require --cfg exact_native --cfg exact_dialogs"
    } else if !cfg!(exact_vectors) && link::plan_uses_vectors(plan) {
        "inline SVG requires --cfg exact_vectors on Android"
    } else if binds_unlinked_shapes(plan) {
        "a bound SVG shape requires --cfg exact_bound_shapes on Android, exact_bound_dashes for its dashes and exact_vector_loops for a loop"
    } else if !(native && cfg!(exact_layout_motion)) && presentation::uses_layout_motion(plan) {
        "Android layout transitions require the layout motion presenter"
    } else if cfg!(all(target_os = "android", not(exact_exit_motion)))
        && link::plan_uses_exits(plan)
    {
        "Android -exact-exit-animation requires --cfg exact_native --cfg exact_exit_motion"
    } else if !cfg!(exact_list_transitions)
        && link::plan_uses_box_lists(plan)
        && exact_core_plan::presentation::uses_list_transition(plan)
    {
        "Android transform transitions require --cfg exact_list_transitions"
    } else if !(native && cfg!(exact_transforms)) && link::plan_uses_android_transforms(plan) {
        "Android transforms require --cfg exact_native --cfg exact_transforms"
    } else if !cfg!(exact_box_transforms) && link::plan_uses_box_lists(plan) {
        "Android box transform lists require --cfg exact_box_transforms"
    } else if !(native && cfg!(exact_gradients)) && link::plan_uses_gradient(plan) {
        "Android linear backgrounds require --cfg exact_native --cfg exact_gradients"
    } else if !cfg!(exact_background_layers) && link::plan_uses_background_layers(plan) {
        "Android radial and layered backgrounds require --cfg exact_background_layers"
    } else if !(native && cfg!(exact_field_decorations)) && exact_core_plan::field_decorations(plan)
    {
        "Android decorations require --cfg exact_native --cfg exact_field_decorations"
    } else if !(native && cfg!(exact_inline_atoms)) && exact_core_plan::atom_faces(plan) {
        "Android atomFaces require --cfg exact_native --cfg exact_inline_atoms"
    } else if !(native && cfg!(exact_atom_press)) && exact_core_plan::atom_press(plan) {
        "Android atompress requires --cfg exact_native --cfg exact_atom_press"
    } else if !(native && cfg!(exact_markdown_field)) && link::plan_uses_markdown_field(plan) {
        "Android markup in a textarea requires --cfg exact_native --cfg exact_markdown_field"
    } else if let Err(error) = link::check_canvas_atoms(plan, cfg!(exact_tier2_text)) {
        error
    } else if !(native && cfg!(exact_backdrop_blur)) && link::plan_uses_progressive_blur(plan) {
        "Android progressive-blur requires --cfg exact_native --cfg exact_backdrop_blur"
    } else if !(native && cfg!(exact_hrefs)) && link::plan_uses_hrefs(plan) {
        "Android external links require --cfg exact_native --cfg exact_hrefs"
    } else if !(native && cfg!(exact_composition)) && link::plan_uses_composition(plan) {
        "Rebuild the Android host with compositionstart, compositionend and isComposing."
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_focus_pairs))
        && link::plan_uses_focus_pairs(plan)
    {
        "An action that takes a FocusEvent requires --cfg exact_native --cfg exact_focus_pairs"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_android_pointer_facts)
        && link::android_pointer_facts(plan)
    {
        "This pointer action requires --cfg exact_android_pointer_facts"
    } else if cfg!(target_os = "android")
        && !(native && cfg!(exact_event_facts))
        && (plan.reads_event_facts() || link::android_pointer_facts(plan))
    {
        "This action reads a field of its event that requires --cfg exact_native --cfg exact_event_facts"
    } else if !(native && cfg!(exact_geometry_observers)) && link::plan_uses_resize(plan) {
        "Android resize and truncationchange require --cfg exact_native --cfg exact_geometry_observers"
    } else if !(native && cfg!(exact_field_sizing)) && link::plan_uses_growing_textarea(plan) {
        "Android field-sizing=\"content\" requires --cfg exact_native --cfg exact_field_sizing"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_vertical_input)
        && link::plan_uses_vertical_input(plan)
    {
        "-exact-text-axis requires --cfg exact_vertical_input"
    } else if cfg!(target_os = "android")
        && !cfg!(exact_window_requests)
        && exact_core_plan::window_requests_required(plan)
    {
        "screencapture and screenbrightness require --cfg exact_window_requests"
    } else if cfg!(debug_assertions)
        && !(native && cfg!(all(exact_scene_admission, exact_caret_color)))
        && link::binds_style(plan, &[StyleId::CaretColor])
    {
        "Android caret-color requires --cfg exact_native --cfg exact_scene_admission --cfg exact_caret_color"
    } else {
        check_colour_boot_admission(
            plan,
            cfg!(exact_dynamic_colours),
            native && cfg!(exact_scene_admission),
        )?;
        #[cfg(exact_field_decorations)]
        link::check_decorations(plan, exact_core_plan::AdmissionHost::AndroidCanvas)?;
        #[cfg(exact_inline_atoms)]
        link::check_atoms(plan)?;
        if !(native && cfg!(exact_native_views)) && link::plan_uses_native_views(plan) {
            return Err(
                "node.NativeView requires --cfg exact_native --cfg exact_native_views".into(),
            );
        }
        return Ok(());
    };
    Err(reason.into())
}

fn from_plan(
    input: &PlanInput,
    session_id: u64,
    platform: Box<dyn StyledPlatform>,
    viewport: Viewport,
) -> Result<CoreEngine, String> {
    let plan = input.plan();
    #[cfg(not(exact_core_product))]
    check_presenters(plan)?;
    #[cfg(not(exact_local_calls))]
    if plan
        .modules
        .iter()
        .any(|row| plan.str(row.package).starts_with("local/"))
    {
        return Err("Android app-owned operations require exact_local_calls".into());
    }
    let host = HostInputs {
        viewport,
        platform,
        column: StyleColumn::Web,
    };
    #[cfg(exact_core_product)]
    let mut engine = CoreEngine::product(input.clone(), session_id, host, LINKS)?;
    #[cfg(not(exact_core_product))]
    let mut engine = {
        let mut links = exact_core_link::ANDROID_STYLES
            .with_clipboard_writer(cfg!(feature = "clipboard-writer"))
            .with_orientationlock(cfg!(exact_orientationlock))
            .with_wakelock(cfg!(exact_wakelock));
        #[cfg(exact_local_calls)]
        {
            links = exact_core_link::android_accounts(links, plan);
        }
        links.property_mask =
            links.property_mask & !exact_core_plan::TABS | exact_core_plan::tabs(plan);
        CoreEngine::selected(input.clone(), session_id, host, links)?
    };
    #[cfg(all(exact_native, exact_android_placement))]
    engine.set_list_placement(true, 0.);
    // Launch tasks run before the activity receives window focus.
    #[cfg(any(exact_page, not(exact_core_product)))]
    engine.set_window_focus(false);
    engine.set_native_button_sizing(true);
    engine.set_portable_symbols(true);
    engine.set_drawn_bars(true);
    engine.set_back_to_first_tab(cfg!(feature = "back-to-first-tab"));
    if exact_core_plan::back_guards_required(plan) {
        engine.select_back_guards()?;
    }
    #[cfg(exact_native)]
    {
        engine.install_field_policy();
        engine.install_field_submit();
    }
    #[cfg(all(
        exact_native,
        any(exact_native_views, exact_own_spinbutton, exact_key_routes)
    ))]
    engine.install_key_receiver();
    #[cfg(all(
        exact_native,
        any(exact_native_views, exact_pointer_events, not(target_os = "android"))
    ))]
    engine.install_hover_receiver();
    Ok(engine)
}

/// Share `app.plan()` across multiple Android Activities in one process (`LLP 1212.003` D3).
pub(crate) fn boot_in_app(
    app: &crate::window::AndroidApp,
    session_id: u64,
    is_primary: bool,
    rooted: bool,
    platform: Box<dyn StyledPlatform>,
    viewport: Viewport,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<crate::ActiveEngine, String> {
    #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
    if let Some(kept) = app.collection.get() {
        let wake = std::sync::Arc::new(wake);
        let answered = wake.clone();
        return crate::collection::start(
            app,
            kept,
            session_id,
            platform,
            viewport,
            move || answered(),
            move |app, platform, plan| {
                let mut engine = from_plan(&plan.into_input(), session_id, platform, viewport)?;
                attach(&mut engine, app, is_primary, rooted, move || wake());
                Ok(engine)
            },
        );
    }
    let mut engine = from_plan(&app.app.plan_input(), session_id, platform, viewport)?;
    attach(&mut engine, app, is_primary, rooted, wake);
    #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
    let engine = crate::ActiveEngine::Core(engine);
    Ok(engine)
}

fn attach(
    engine: &mut CoreEngine,
    app: &crate::window::AndroidApp,
    is_primary: bool,
    rooted: bool,
    wake: impl Fn() + Send + Sync + 'static,
) {
    engine.set_rooted(rooted);
    #[cfg(any(test, exact_android_delivery))]
    if app.release_sequence != 0 {
        engine.update_host_facts(|facts| facts.delivery.seq = app.release_sequence);
    }
    #[cfg(any(test, all(exact_android_delivery, exact_update_refusals)))]
    if !app.refused().0.is_empty() {
        engine.update_host_facts(|facts| facts.delivery.refused = app.refused().clone());
    }
    // Attaching shares the installed store with the app's other windows (LLP 1172.009 E7).
    #[cfg(any(test, exact_root_settings))]
    if let Some(settings) = &app.settings {
        engine.set_root_settings(settings.clone());
    }
    engine.attach_app(app.app.clone(), is_primary, wake);
}

#[cfg(feature = "ibex-carrier")]
pub(crate) fn open_ibc_carrier(
    engine: &CoreEngine,
    ibc: Option<Vec<u8>>,
) -> Result<Option<exact_core_engine::ibex_carrier::IbexAppCarrier>, String> {
    let needs_ibc = exact_core_plan::has_app_sources(engine.plan());
    match ibc {
        Some(bytes) if bytes.is_empty() => Err("empty app.ibc bytecode is not allowed".into()),
        Some(bytes) => {
            let carrier = engine.open_ibex_carrier(bytes, exact_js_api::EngineConfig::default());
            #[cfg(all(exact_app_http, exact_local_calls))]
            let carrier = carrier.and_then(|carrier| {
                carrier.with_http_transport(std::sync::Arc::new(crate::app_http::NoRequests))
            });
            #[cfg(exact_app_secrets)]
            let carrier = carrier.and_then(crate::kept_secrets::keep);
            #[cfg(exact_local_calls)]
            let carrier = carrier.map(crate::local_calls::configure);
            #[cfg(not(exact_local_calls))]
            let carrier = carrier.map(|carrier| carrier.with_local_arrays());
            carrier
                .map(Some)
                .map_err(|e| format!("open_ibex_carrier: {e}"))
        }
        None if needs_ibc && !cfg!(exact_app_library) => {
            Err("plan declares app sources but app.ibc bytecode was not provided".into())
        }
        None => Ok(None),
    }
}

#[cfg(not(feature = "ibex-carrier"))]
pub(crate) fn refuse_unlinked_ibc(
    engine: &CoreEngine,
    ibc: Option<Vec<u8>>,
    #[cfg(exact_rust_sources)] rust_sources: &[&str],
) -> Result<(), String> {
    let _ = engine;
    if ibc.is_some() {
        return Err("app.ibc requires exact-android built with --features ibex-carrier".into());
    }
    #[cfg(all(exact_rust_sources, not(exact_app_library)))]
    if !exact_core_plan::app_source_names(engine.plan()).eq(rust_sources.iter().copied()) {
        return Err("plan and linked Rust app sources differ. Register the plan's app sources in order with register_rust_sources!".into());
    }
    #[cfg(all(exact_rust_sources, exact_app_library))]
    if !rust_sources
        .iter()
        .all(|name| exact_core_plan::app_source_names(engine.plan()).any(|src| src == *name))
    {
        return Err("plan and linked Rust app sources differ. Register the plan's app sources in order with register_rust_sources!".into());
    }
    #[cfg(not(any(exact_rust_sources, exact_app_library)))]
    if exact_core_plan::has_app_sources(engine.plan()) {
        return Err(
            "plan declares app sources and requires exact-android built with --features ibex-carrier"
                .into(),
        );
    }
    Ok(())
}

#[cfg(all(
    feature = "ibex-carrier",
    not(exact_local_calls),
    not(exact_app_library)
))]
pub(crate) fn pump_loader_with_ibex<T: exact_loader::Transport>(
    engine: &mut CoreEngine,
    loader: &mut exact_loader::Loader<<CoreEngine as exact_engine_api::Engine>::Capability>,
    transport: &mut T,
    ibex: &mut Option<exact_core_engine::ibex_carrier::IbexAppCarrier>,
    now_ms: u64,
) {
    const MAX_PUMP_ROUNDS: usize = 16;
    for round in 0..MAX_PUMP_ROUNDS {
        let _ = engine.sync_auth_fence();
        let _ = loader.pump(engine, transport, now_ms);
        let progressed = ibex.as_mut().is_some_and(|carrier| {
            let (verdicts, fenced) =
                exact_core_engine::ibex_carrier::drive_ibex_calls_with_fence(engine, carrier);
            !verdicts.is_empty() || fenced
        });
        if !progressed {
            break;
        }
        if round + 1 == MAX_PUMP_ROUNDS {
            let _ = engine.sync_auth_fence();
            let _ = loader.pump(engine, transport, now_ms);
        }
    }
}
