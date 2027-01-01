/// One owner-thread Android session holding the engine, loader, and retained scene snapshot.
pub struct Session {
    #[cfg(any(test, exact_android_diagnostics))]
    next_report: u64,
    /// How many journal lines the log has read.
    #[cfg(any(test, exact_android_diagnostics))]
    next_line: usize,
    pub(crate) engine: ActiveEngine,
    #[cfg(all(
        exact_android_world,
        any(
            exact_world_models,
            all(exact_android_open_url, not(target_os = "android"))
        )
    ))]
    models: Box<jni::ModelRequests>,
    #[cfg(exact_native)]
    shown_identity: exact_engine_api::ShownIdentity,
    loader: Loader<<core_engine::CoreEngine as Engine>::Capability>,
    transport: QueueTransport,
    #[cfg(exact_rust_sources)]
    source_calls: sources::SourceCalls,
    #[cfg(exact_rust_sources)]
    provider: Option<(SourceWake, SourceProvider)>,
    #[cfg(all(target_os = "android", feature = "clipboard-writer"))]
    clipboard: clipboard::Writes,
    pub(crate) snapshot: Snapshot,
    pub(crate) roots: Vec<u32>,
    pub(crate) cover_roots: BTreeSet<u32>,
    pub(crate) prev_quiet: BTreeMap<u32, (f32, f32, bool)>,
    /// The generation sent for each node, and whether it was disabled.
    pub(crate) sent_nodes: HashMap<u32, (u32, bool)>,
    pub(crate) sent_geom: HashMap<u32, crate::delta::SentGeom>,
    pub(crate) sent_geom_walks: u64,
    pub(crate) sent_children: HashMap<u32, Vec<u32>>,
    pub(crate) sent_inert: BTreeSet<u32>,
    pub(crate) sent_entry_nodes: BTreeSet<u32>,
    #[cfg(all(exact_native, exact_scene_admission))]
    pub(crate) sent_scopes: HashMap<u32, material::ScopeKey>,
    #[cfg(any(
        exact_dynamic_colours,
        all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
    ))]
    pub(crate) dynamic_colours: dynamic_colours::DynamicColourState,
    pub(crate) gesture_nodes: BTreeSet<u32>,
    pub(crate) prev_gesture_styles: HashMap<u32, (u8, [u32; 6], [u32; 2])>,
    dynamic_test_ids: bool,
    pub(crate) test_ids: HashMap<u32, String>,
    pub(crate) delta_buf: Vec<u8>,
    /// The elements that the next delta removes and that play keyframes on their way out.
    #[cfg(all(exact_native, any(exact_exit_motion, not(target_os = "android"))))]
    leaving: Vec<crate::exit_motion::Leaving>,
    dark: bool,
    /// Screen orientation and text size preferences for the next resize.
    #[cfg(any(test, exact_screen_turn, exact_android_large_text))]
    screen_turn: u32,
    #[cfg(any(exact_app_scheme, not(exact_core_product)))]
    app_scheme: app_scheme::AppScheme,
    pub(crate) pending_theme_refresh: bool,
    pub(crate) flight: FlightState,
    pub(crate) next_flight_seq: u64,
    pub(crate) need_whole_delta: bool,
    take_failed: bool,
    #[cfg(any(exact_back_fence, not(target_os = "android")))]
    pub(crate) snapshot_back_top: Option<u64>,
    #[cfg(any(exact_back_fence, not(target_os = "android")))]
    pub(crate) snapshot_back_popped: Vec<u64>,
    #[cfg(any(exact_back_fence, not(target_os = "android")))]
    pub(crate) snapshot_col_rects: Vec<exact_route::ColumnRect>,
    #[cfg(all(not(exact_native), any(exact_back_fence, not(target_os = "android"))))]
    pub(crate) snapshot_selected_orders: Option<core::ops::Range<u32>>,
    #[cfg(all(exact_native, any(exact_back_fence, not(target_os = "android"))))]
    pub(crate) snapshot_back_guarded: bool,
    #[cfg(all(exact_native, any(exact_page_keyframes, not(target_os = "android"))))]
    pub(crate) snapshot_page_motion: page_motion::PageMotions,
    #[cfg(any(not(exact_core_product), exact_clock, exact_wall_clock))]
    pub(crate) deadline: deadlines::DeadlineState,
    #[cfg(any(exact_wall_clock, not(exact_core_product)))]
    pub(crate) wall_clock: exact_core_plan::host_facts::HostFacts,
    pub(crate) error: String,
    #[cfg(any(exact_sounds, not(target_os = "android")))]
    sounds: sounds::Sounds,
    #[cfg(all(feature = "tier2-text", exact_tier2_text))]
    pub(crate) tier2_delta: tier2_text::Tier2DeltaState,
    #[cfg(all(exact_native, exact_video))]
    pub(crate) live_videos: BTreeSet<u32>,
    #[cfg(all(exact_native, exact_audio))]
    pub(crate) sent_audio: Vec<u8>,
    #[cfg(exact_vectors)]
    pub(crate) live_vectors: BTreeSet<u32>,
    #[cfg(feature = "ibex-carrier")]
    pub(crate) ibex: Option<exact_core_engine::ibex_carrier::IbexAppCarrier>,
    #[cfg(exact_activities)]
    activity_sends: activities::Waiting,
    #[cfg(exact_local_calls)]
    local_calls: local_calls::LocalCalls,
    #[cfg(all(feature = "data-actor", exact_local_calls))]
    data_actor: Option<Box<data_actor::Actor>>,
    #[cfg(all(exact_app_http, feature = "ibex-carrier", exact_local_calls))]
    app_http: app_http::AppHttp,
    #[cfg(exact_app_library)]
    app_libraries: app_library::AppLibraryState,
    #[cfg(all(exact_native, exact_transforms))]
    pub(crate) live_transforms: BTreeSet<u32>,
    #[cfg(all(exact_native, exact_gradients))]
    pub(crate) gradient_schemes: BTreeMap<u32, bool>,
    #[cfg(all(exact_native, exact_markdown_labels))]
    pub(crate) atom_schemes: schemed_rows::Schemes,
    #[cfg(all(exact_native, exact_field_decorations))]
    pub(crate) decoration_schemes: schemed_rows::Schemes,
    #[cfg(all(exact_native, exact_backdrop_blur))]
    pub(crate) sent_backdrops: Vec<(u32, f32)>,
    #[cfg(all(exact_native, exact_hrefs))]
    pub(crate) snapshot_auth_epoch: u64,
    #[cfg(all(exact_native, exact_dialogs))]
    pub(crate) dialogs: dialogs::DialogHostState,
    #[cfg(any(
        exact_list_reveals,
        exact_field_commands,
        exact_android_frames,
        exact_media_seek,
        exact_canvas_capture,
        exact_show_picker,
        exact_motion_transaction,
        exact_video_picture
    ))]
    host_commands: Vec<exact_core_engine::HostCommand>,
    /// The scene to encode shows its changes without a transition.
    #[cfg(exact_motion_transaction)]
    still: bool,
    /// The motions that actions await in the scene to encode: a ticket and an element.
    #[cfg(exact_motion_results)]
    awaited: Vec<(u32, u32)>,
    #[cfg(all(exact_native, exact_native_views))]
    pub(crate) live_native_views: BTreeSet<u32>,
    #[cfg(all(exact_native, exact_native_views))]
    pub(crate) live_native_view_flags: BTreeMap<u32, (bool, bool)>,
    #[cfg(all(exact_native, exact_native_views))]
    pub(crate) native_view_colours: native_views::Colours,
    #[cfg(all(exact_native, exact_geometry_observers))]
    sizes: sizes::Sizes,
    /// The last answer of `take_shown_surfaces`.
    #[cfg(all(exact_native, any(exact_android_surfaces, exact_android_world, test)))]
    shown_surfaces: Vec<u8>,
    #[cfg(test)]
    seed_drop_quiet_interval: bool,
    #[cfg(test)]
    seed_ignore_dark: bool,
    #[cfg(test)]
    seed_ignore_colour_scope: bool,
    #[cfg(test)]
    seed_force_full_delta: bool,
    pub(crate) seed_eager_ack: bool,
    pub(crate) seed_skip_encoder_reset_on_refuse: bool,
}

/// Optional inputs owned or borrowed by one attempt to open a session.
#[derive(Default)]
pub struct BootInputs<'a> {
    pub dark: bool,
    #[cfg(exact_material_type)]
    pub material: Option<exact_core::style_ir::BodyFont>,
    pub kept: Option<&'a [u8]>,
    pub ibc: Option<Vec<u8>>,
    #[cfg(all(exact_local_calls, feature = "data-actor"))]
    /// Retained sources and a wake callback. A wake can race session teardown.
    /// Post through a weak owner and ignore the wake if the session has ended.
    pub data_actor: Option<(Vec<String>, std::sync::Arc<dyn Fn() + Send + Sync>)>,
    /// The rows of `event_streams`, as `Manifest::android_streams` gives them.
    #[cfg(exact_event_streams)]
    pub event_streams: &'a str,
    /// Explicit Rust drivers can supply names and drive SourceSession themselves.
    /// The JNI launcher always pairs the names with a factory via with_linked_sources.
    #[cfg(exact_rust_sources)]
    pub rust_sources: &'a [&'a str],
    #[cfg(exact_rust_sources)]
    pub source_provider: Option<(SourceWake, SourceFactory)>,
    #[cfg(any(test, exact_reduced_motion))]
    pub reduced_motion: bool,
    #[cfg(any(test, exact_screen_turn, exact_android_large_text))]
    pub screen_turn: u32,
    #[cfg(any(exact_wall_clock, not(exact_core_product)))]
    pub wall_clock: Option<WallClockSample>,
}
