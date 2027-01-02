//! Android hybrid host session over the shared Exact engine and scene (LLP 1207 D5, Q2).
//!
//! Draws layout boxes, borders, text, images, and lists through HWUI `RenderNode`s while
//! delegating text input, accessibility, scroll physics, and networking to native Android
//! platform primitives. Every mutable state hangs off [`Session`] (P12).

#[cfg(exact_native)]
use exact_engine_api::InsetViewport;
use exact_engine_api::{
    Engine, Event, FailureKind, KeptAnswers, Reply, SafeAreaInsets, ScrollMotion, ScrollPosition,
    Verdict, Viewport,
};
use exact_loader::Loader;
use exact_route::loc::is_web_url;
#[cfg(exact_native)]
use exact_scene::{FieldHints, Gesture, NativeEvent};
use exact_scene::{Snapshot, Target};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[cfg(exact_activities)]
mod activities;
#[cfg(all(exact_app_http, feature = "ibex-carrier", exact_local_calls))]
pub mod app_http;
#[cfg(exact_app_library)]
pub mod app_library;
#[cfg(any(exact_app_scheme, not(exact_core_product)))]
mod app_scheme;
#[cfg(all(exact_native, exact_markdown_labels))]
mod atoms;
#[cfg(all(exact_native, exact_audio))]
pub mod audio;
#[cfg(all(exact_native, exact_backdrop_blur))]
mod backdrop_blur;
#[cfg(all(exact_native, exact_canvas_capture))]
mod captures;
#[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
mod collection;
#[cfg(all(exact_native, exact_context_events))]
mod context;
mod core_engine;
#[cfg(any(not(exact_core_product), exact_clock, exact_wall_clock))]
pub mod deadlines;
mod delta;
#[cfg(all(exact_native, exact_dialogs))]
pub mod dialogs;
#[cfg(any(
    exact_dynamic_colours,
    all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
))]
pub mod dynamic_colours;
pub mod entries_delta;
#[cfg(all(exact_native, any(exact_exit_motion, not(target_os = "android"))))]
mod exit_motion;
#[cfg(any(test, exact_exit_motion))]
mod exit_player;
#[cfg(all(exact_native, exact_field_decorations))]
mod field_decorations;
pub mod fields;
pub mod flight;
#[cfg(any(test, exact_focus_groups))]
mod focus;
#[cfg(all(exact_native, exact_android_frames))]
mod frames;
pub mod gestures;
#[cfg(all(exact_native, exact_gradients))]
mod gradient_layers;
#[cfg(all(exact_native, exact_gradients))]
mod gradients;
pub mod http;
#[cfg(any(target_os = "android", exact_android_open_url))]
mod jni;
mod jni_measure;
#[cfg(any(test, exact_app_secrets))]
mod kept_secrets;
#[cfg(exact_app_library)]
pub(crate) mod library_factory;
#[cfg(all(exact_app_library, exact_app_http, not(exact_no_library_http)))]
pub mod library_http;
#[cfg(any(
    test,
    all(
        exact_app_library,
        any(
            exact_app_timers,
            exact_app_life,
            exact_app_library_secrets,
            exact_app_files,
            exact_app_background,
            exact_app_packages,
            exact_app_platform,
            exact_app_streams,
            exact_app_refresh
        )
    )
))]
pub mod library_services;
#[cfg(all(exact_app_secrets, exact_rust_sources))]
pub use kept_secrets::query_secrets;
#[cfg(all(feature = "data-actor", exact_local_calls))]
pub mod data_actor;
#[cfg(any(test, exact_android_keyframes, exact_exit_motion, exact_page_keyframes))]
mod keyframes;
#[cfg(any(test, exact_layout_motion))]
mod layout_motion;
mod loader;
#[cfg(exact_local_calls)]
mod local_calls;
#[cfg(exact_native)]
mod material;
mod measure;
#[cfg(all(exact_native, exact_native_views))]
pub mod native_views;
#[cfg(any(test, exact_page_keyframes))]
mod page_keyframes;
#[cfg(all(exact_native, any(exact_page_keyframes, not(target_os = "android"))))]
pub mod page_motion;
#[cfg(exact_show_picker)]
mod pickers;
#[cfg(exact_video_picture)]
mod picture;
#[cfg(all(exact_native, exact_android_placement))]
mod placement;
#[cfg(all(exact_native, any(exact_video, exact_audio)))]
pub mod player;
#[cfg(all(exact_native, exact_dialogs))]
mod route_sheets;
#[cfg(all(exact_native, any(exact_markdown_labels, exact_field_decorations)))]
mod schemed_rows;
#[cfg(exact_media_seek)]
mod seeks;
#[cfg(all(exact_native, any(exact_android_shortcuts, not(target_os = "android"))))]
mod shortcuts;
#[cfg(all(exact_native, exact_geometry_observers))]
mod sizes;
#[cfg(any(exact_sounds, not(target_os = "android")))]
pub mod sounds;
#[cfg(exact_rust_sources)]
mod sources;
#[cfg(exact_event_streams)]
pub mod streams;
#[cfg(all(exact_native, any(exact_android_surfaces, exact_android_world, test)))]
mod surfaces;
#[cfg(exact_canvas_images)]
pub mod symbols;
#[cfg(all(feature = "tier2-text", exact_tier2_text))]
pub mod tier2_text;
#[cfg(any(all(exact_native, exact_transforms), all(exact_native, exact_hrefs)))]
pub mod transforms;
#[cfg(exact_vectors)]
pub mod vectors;
#[cfg(all(exact_native, exact_video))]
pub mod video;
#[cfg(any(exact_wall_clock, not(exact_core_product)))]
pub mod wall_clock;
#[cfg(any(exact_widget_values, test))]
mod widgets;
pub mod window;
mod wire;

pub use delta::{wire_role, POSN_MAGIC};
#[cfg(all(exact_rust_sources, any(target_os = "android", exact_android_open_url)))]
#[doc(hidden)]
pub use jni::source_jni;
pub(crate) use measure::CachedMeasure;
pub use measure::{AndroidMeasure, FixedMeasure};
#[cfg(exact_query_files)]
pub use sources::query_files;
#[cfg(exact_rust_sources)]
pub use sources::{
    query_worker, SourceFactory, SourceProvider, SourceRegistration, SourceResult, SourceSession,
    SourceWake,
};

#[cfg(not(exact_core_product))]
pub use core_engine::check_colour_boot_admission;
#[cfg(any(not(exact_core_product), exact_clock, exact_wall_clock))]
pub use deadlines::{ScheduledDeadline, WakeOutcome};
pub use flight::FlightState;
pub(crate) use http::QueueTransport;
pub use http::{
    decode_http_headers, encode_http_headers, encode_http_requests, failure_kind_from_wire,
    launch_urls, preload_stands_in, PendingHttp,
};
#[cfg(any(exact_wall_clock, not(exact_core_product)))]
pub use wall_clock::WallClockSample;

/// Maximum accepted HTTP API response body size (1 MiB, aligned with Apple per `LLP 1172.000` E16 / `LLP 1240.001` D4).
pub const BODY_CEILING: usize = 1_048_576;
/// The canvas's code for a finished scroll, clear of the [`NativeEvent`] kinds.
const SCROLL_ENDED: u32 = 255;

/// Maximum scene depth traversed when tracking ancestors on the Android wire encoder,
/// matching the Contract parser's 256-level nesting bound (`contract/syntax/src/parser.rs`).
pub(crate) const MAX_SCENE_DEPTH: usize = 256;

/// Lower 20 bits of `exact_scene::Node::flags` forwarded onto the Android wire (`0..=19`).
/// Higher scene-node flags (`imageLazy`, `autofocus`, future bits) are masked off before ORing
/// Android-synthesized accessibility and overlay bits (`20..=31`) so they cannot collide.
pub const NODE_WIRE_FLAGS_MASK: u32 = (1 << 20) - 1;

const _: () = assert!(
    exact_scene::flag::FIELDMULTILINE == 1 << 19
        && exact_scene::flag::IMAGELAZY == NODE_WIRE_FLAGS_MASK + 1
);

/// Marks a tab list that platform tabs can replace. On other nodes, only a read-only field sets it.
pub const FLAG_TAB_BAR: u32 = exact_scene::flag::FIELDREADONLY;
const _: () = assert!(FLAG_TAB_BAR == 1 << 9);

/// The page already leaves room for the marked list. Only an editable field sets it elsewhere.
pub const FLAG_TAB_SLOT: u32 = exact_scene::flag::FIELDEDITABLE;
const _: () = assert!(FLAG_TAB_SLOT == 1 << 8);

/// Marks a `label`: a tap on it that no control takes goes to its checkbox or switch. Only a field
/// sets this bit elsewhere.
pub const FLAG_TOGGLE_LABEL: u32 = exact_scene::flag::FIELDMULTILINE;

/// A text selects its words. A box owns one selection across its descendants.
pub const FLAG_SELECTABLE: u32 = exact_scene::flag::FIELDLITERAL;
/// A passive box or label stops inheriting selection at this boundary.
pub const FLAG_SELECTION_EXCLUDED: u32 = exact_scene::flag::FIELDCOMPUTED;

/// On a scroller, its drag hides the software keyboard.
pub const FLAG_KEYBOARD_ON_DRAG: u32 = exact_scene::flag::FIELDLITERAL;

/// On a scroller, its drag takes the software keyboard along.
pub const FLAG_KEYBOARD_FOLLOWS: u32 = exact_scene::flag::FIELDCOMPUTED;

/// On a scroller, it hears a finger begin and end a drag. Only a field sets this bit elsewhere.
pub const FLAG_SCROLL_DRAGS: u32 = exact_scene::flag::FIELDFOCUS;
const _: () = assert!(FLAG_SCROLL_DRAGS == 1 << 12);

/// On a scroller, it shows a row and hides the row's Delete. Only a field or a `label` sets
/// this bit elsewhere.
pub const FLAG_SWIPE_ROW: u32 = exact_scene::flag::FIELDMULTILINE;

/// On a scroller, a pull at its top sends `refresh`. Only a field sets this bit elsewhere.
pub const FLAG_REFRESH: u32 = exact_scene::flag::FIELDINPUT;

/// On a scroller, its refresh indicator stays. Only a field sets this bit elsewhere.
pub const FLAG_REFRESHING: u32 = exact_scene::flag::FIELDCHANGE;

/// On a scroller, a person zooms its child, and its scroll row ends with the most that it grows.
/// Only a field sets this bit elsewhere.
pub const FLAG_SCROLL_ZOOM: u32 = exact_scene::flag::FIELDBLUR;

/// Wire flag bit (`1 << 17`, repurposing `AUTHOREDINERT`, which travels in `inert: u8`)
/// forwarding `exact_scene::flag::FIELDBARE` onto Android `SceneNode.flags`.
pub const FLAG_FIELD_BARE: u32 = 1 << 17;

/// Wire flag bits (`20..=24`, `27..=31`) projecting `exact_scene::Authored::state` onto Android
/// `SceneNode.flags` (`LLP 1209.005` D1/D3).
pub const FLAG_AX_SELECTED: u32 = 1 << 20;
/// Checked state (`aria-checked="true"`).
pub const FLAG_AX_CHECKED: u32 = 1 << 21;
/// Pressed state (`aria-pressed="true"`).
pub const FLAG_AX_PRESSED: u32 = 1 << 22;
/// Expanded state (`aria-expanded="true"`).
pub const FLAG_AX_EXPANDED: u32 = 1 << 23;
/// Hidden from assistive technology (`aria-hidden="true"`).
pub const FLAG_AX_HIDDEN: u32 = 1 << 24;

/// The canvas skips this subtree. Descendants can outlive the cover without another
/// geometry update, so only its root carries this flag.
pub const FLAG_COVERED: u32 = 1 << 25;

/// Wire flag bit (`1 << 26`) marking a native `<dialog>` / `role="alertdialog"` root node so the
/// main page canvas skips painting/hitting/exposing it inline at `(0, 0)` while `ExactDialogHost`
/// presents open dialogs modally.
pub const FLAG_DIALOG_ROOT: u32 = 1 << 26;

/// Polite live region (`aria-live="polite"`).
pub const FLAG_AX_LIVE_POLITE: u32 = 1 << 27;
/// Assertive live region (`aria-live="assertive"`).
pub const FLAG_AX_LIVE_ASSERTIVE: u32 = 1 << 28;
/// Both live bits set encodes explicit `aria-live="off"`, overriding implicit role liveness
/// (`role="status"`, `role="alert"`, `role="log"`).
pub const FLAG_AX_LIVE_OFF: u32 = FLAG_AX_LIVE_POLITE | FLAG_AX_LIVE_ASSERTIVE;
/// Invalid form-control state (`aria-invalid="true"`).
pub const FLAG_AX_INVALID: u32 = 1 << 29;
/// Determinate range value present. When set in `MASK_GEOM`, an entry `(node_id, millionths)`
/// where `millionths <= AX_VALUE_MAX` is carried in the optional trailing `AXVL` block.
pub const FLAG_AX_VALUED: u32 = 1 << 30;
/// Explicit `aria-expanded="false"`, distinct from omitted `aria-expanded` (`EXPANDED_STATE_UNDEFINED`).
pub const FLAG_AX_COLLAPSED: u32 = 1 << 31;

/// `"EXMT"` as a little-endian word: this scene shows its changes without a transition.
#[cfg(exact_motion_transaction)]
pub(crate) const STILL_TAIL_MAGIC: u32 = 0x4558_4D54;
/// `"EXMA"` as a little-endian word, before the motions that actions await in this scene.
#[cfg(exact_motion_results)]
pub(crate) const AWAITED_MAGIC: u32 = 0x4558_4D41;
/// Little-endian magic tag `"AXVL"` identifying the optional accessibility range-value tail
/// emitted right after `ENTR` whenever one or more delta nodes carry [`FLAG_AX_VALUED`] (`P9`).
pub const AX_VALUE_TAIL_MAGIC: u32 = 0x4C56_5841;
/// Maximum normalized accessibility range value in millionths (`1.0 == 1_000_000`).
pub const AX_VALUE_MAX: u32 = 1_000_000;

#[cfg(any(test, all(target_os = "android", feature = "clipboard-writer")))]
mod clipboard;

/// The linked `writeHtml` or `writePng` calls the package's sanitizer through JNI.
#[cfg(all(
    target_os = "android",
    any(feature = "clipboard-html", feature = "clipboard-png")
))]
use exact_pkg_clipboard as _;

#[cfg(not(any(exact_collection, not(any(target_os = "android", exact_core_product)))))]
type ActiveEngine = core_engine::CoreEngine;
#[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
use collection::ActiveEngine;
use core_engine::core;

include!("session_state.rs");

const VIEWPORT_SCHEME: bool = cfg!(any(exact_viewport_scheme, not(exact_core_product)));
const DARK: u32 = 1 << 4;

fn resize_error(engine: &ActiveEngine, name: &str, verdict: Verdict) -> Option<String> {
    if matches!(verdict, Verdict::Accepted | Verdict::Idle) {
        return None;
    }
    let why = engine
        .resize_refusal()
        .map(|r| r.detail)
        .unwrap_or_default();
    Some(format!("{name} refused: {verdict:?} {why}"))
}

/// Gives the page the whole window with its insets, or the part inside them. A page that opens in the size that the
/// host's first [`Session::resize_window`] reports is laid out once.
#[cfg(exact_native)]
fn fit(
    engine: &mut ActiveEngine,
    window: Viewport,
    bars: SafeAreaInsets,
    cover: bool,
) -> Option<String> {
    let inside =
        Some(window::inside(window, bars)).filter(|it| !cover && it.width > 0. && it.height > 0.);
    let (page, edges) = inside.map_or((window, bars), |page| (page, SafeAreaInsets::default()));
    let verdict = engine.resize_with_insets(page, edges);
    resize_error(engine, "resize", verdict)
}

impl Session {
    #[inline]
    fn engine(&self) -> &ActiveEngine {
        &self.engine
    }

    #[inline]
    pub(crate) fn engine_mut(&mut self) -> &mut ActiveEngine {
        &mut self.engine
    }

    fn post_one(&mut self, event: Event, now_ms: u64) -> bool {
        if self.engine.post(event) != Verdict::Queued {
            return false;
        }
        let verdict = self.engine.run();
        self.pump_loader(now_ms);
        matches!(
            verdict,
            Verdict::Accepted | Verdict::Idle | Verdict::Dropped
        )
    }

    /// Run queued engine work until `Idle`, returning the last non-idle verdict (`LLP 1246.000` D3).
    pub(crate) fn drain_engine(&mut self) -> Verdict {
        let mut last = Verdict::Idle;
        loop {
            let v = self.engine.run();
            if v == Verdict::Idle {
                return last;
            }
            #[cfg(feature = "app-modules")]
            if let Some(why) = self.engine.view_event_refusal() {
                self.error = why.into();
            }
            last = v;
        }
    }

    /// Boot a compiled plan with the initial viewport, safe-area insets, and text measurer.
    pub fn boot<M: AndroidMeasure>(
        plan: &[u8],
        session_id: u64,
        viewport: Viewport,
        insets: SafeAreaInsets,
        measure: M,
    ) -> Result<Self, String> {
        Self::boot_with_kept(plan, session_id, viewport, insets, measure, None)
    }

    /// Boot a compiled plan with an optional persisted `EXKP` kept-answers image (`LLP 1240.002` D4).
    pub fn boot_with_kept<M: AndroidMeasure>(
        plan: &[u8],
        session_id: u64,
        viewport: Viewport,
        insets: SafeAreaInsets,
        measure: M,
        kept: Option<&[u8]>,
    ) -> Result<Self, String> {
        Self::boot_with_kept_and_ibc(plan, session_id, viewport, insets, measure, kept, None)
    }

    /// Boot a compiled plan with optional persisted `EXKP` kept-answers and optional precompiled
    /// `app.ibc` `ibex3` bytecode (`LLP 1208`).
    pub fn boot_with_kept_and_ibc<M: AndroidMeasure>(
        plan: &[u8],
        session_id: u64,
        viewport: Viewport,
        insets: SafeAreaInsets,
        measure: M,
        kept: Option<&[u8]>,
        ibc: Option<Vec<u8>>,
    ) -> Result<Self, String> {
        Self::boot_with_inputs(
            plan,
            session_id,
            viewport,
            insets,
            measure,
            BootInputs {
                kept,
                ibc,
                ..Default::default()
            },
        )
    }

    /// Consume the launch inputs even if decoding the plan fails.
    pub fn boot_with_inputs<M: AndroidMeasure>(
        plan: &[u8],
        session_id: u64,
        viewport: Viewport,
        insets: SafeAreaInsets,
        measure: M,
        inputs: BootInputs<'_>,
    ) -> Result<Self, String> {
        let (engine, _) = core_engine::boot_with_plan(
            plan,
            session_id,
            Box::new(CachedMeasure::new(measure)),
            viewport,
        )?;
        Self::open_window(engine.into(), viewport, insets, inputs, "/", None)
    }

    fn open_window(
        mut engine: ActiveEngine,
        viewport: Viewport,
        insets: SafeAreaInsets,
        inputs: BootInputs<'_>,
        url: &str,
        saved_nav: Option<&[u8]>,
    ) -> Result<Self, String> {
        #[cfg(any(exact_wall_clock, not(exact_core_product)))]
        let wall_clock = wall_clock::launch_facts(&mut engine, inputs.wall_clock);
        #[cfg(exact_material_type)]
        engine.stage_window_font(inputs.material);
        #[cfg(exact_event_streams)]
        engine.declare_event_streams(inputs.event_streams);
        let dark = inputs.dark;
        let preferences = if VIEWPORT_SCHEME && dark { DARK } else { 0 };
        #[cfg(any(test, exact_reduced_motion))]
        let preferences = preferences | u32::from(inputs.reduced_motion);
        #[cfg(any(test, exact_screen_turn, exact_android_large_text))]
        let preferences = preferences | window::screen_bits(inputs.screen_turn);
        if preferences != 0
            && !matches!(
                engine.resize_preferences(preferences),
                Verdict::Accepted | Verdict::Idle
            )
        {
            return Err("the window refused its initial preferences".into());
        }
        #[cfg(feature = "ibex-carrier")]
        let carrier = core_engine::open_ibc_carrier(&engine, inputs.ibc)?;
        #[cfg(not(feature = "ibex-carrier"))]
        core_engine::refuse_unlinked_ibc(
            &engine,
            inputs.ibc,
            #[cfg(exact_rust_sources)]
            inputs.rust_sources,
        )?;
        // The window opens without what it refuses, and the host logs why.
        let mut errors = Vec::new();
        #[cfg(exact_native)]
        let cover = engine.viewport_cover();
        #[cfg(exact_native)]
        errors.extend(fit(&mut engine, viewport, insets, cover));
        #[cfg(not(exact_native))]
        let _ = (viewport, insets);
        let kept = inputs.kept.filter(|b| !b.is_empty());
        let open = |engine: &mut ActiveEngine, url: &str| {
            match kept {
                Some(bytes) => engine.open_kept(url, bytes),
                None => engine.open(url),
            }
            .map_err(|r| {
                #[cfg(exact_android_diagnostics)]
                log_warning(style_warning("launch", &r.detail));
                format!(
                    "the window refused to open {}: {:?} ({})",
                    window::url_named(url),
                    r.reason,
                    r.fix
                )
            })
        };
        match open(&mut engine, url) {
            // A link or an old reminder can name a page that this version does not have.
            Err(_) if url != "/" && (url.starts_with('/') || is_web_url(url)) => {
                open(&mut engine, "/")?
            }
            opened => opened?,
        };
        if let Some(bytes) = saved_nav.filter(|b| !b.is_empty()) {
            errors.extend(engine.restore_nav_snapshot(bytes).err());
        }
        // The plan told only what the root always has. A conditional value is known now.
        #[cfg(exact_native)]
        if engine.viewport_cover() != cover {
            errors.extend(fit(&mut engine, viewport, insets, !cover));
        }
        #[cfg(exact_native)]
        let shown_identity = exact_engine_api::ShownInputs::shown_identity(core(&mut engine));
        #[cfg(all(exact_native, exact_dialogs))]
        let dialog_commands_enabled = engine.select_dialog_commands().unwrap_or(false);
        #[cfg(all(exact_native, exact_hrefs))]
        let snapshot_auth_epoch = engine.seen_auth_epoch();
        #[cfg(any(not(exact_core_product), exact_clock, exact_wall_clock))]
        let deadline = {
            let mut d = deadlines::DeadlineState::default();
            let clock = std::rc::Rc::clone(&d.clock);
            if exact_engine_api::Deadlines::live_clock(
                core(&mut engine),
                Box::new(move || clock.now_ms()),
            ) == Verdict::Accepted
            {
                d.live_installed = true;
            }
            d
        };
        let plan = engine.plan();
        let dynamic_test_ids = plan.bindings.iter().any(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == exact_core_plan::vocab::PropId::TestId as u16
                && exact_core_plan::direct(&plan.code_at(b.expr), exact_plan::Opcode::Str).is_none()
        });
        #[cfg(exact_rust_sources)]
        let provider = inputs
            .source_provider
            .filter(|_| !inputs.rust_sources.is_empty());
        let mut session = Self {
            engine,
            #[cfg(exact_native)]
            shown_identity,
            #[cfg(all(
                exact_android_world,
                any(
                    exact_world_models,
                    all(exact_android_open_url, not(target_os = "android"))
                )
            ))]
            models: Default::default(),
            loader: Loader::new(BODY_CEILING),
            transport: QueueTransport::new(),
            #[cfg(exact_rust_sources)]
            source_calls: Default::default(),
            #[cfg(exact_rust_sources)]
            provider: provider.map(sources::start_provider),
            #[cfg(all(target_os = "android", feature = "clipboard-writer"))]
            clipboard: Default::default(),
            snapshot: Snapshot::default(),
            roots: Vec::new(),
            cover_roots: BTreeSet::new(),
            prev_quiet: BTreeMap::new(),
            sent_nodes: HashMap::with_capacity(512),
            sent_geom: HashMap::new(),
            sent_geom_walks: 0,
            sent_children: HashMap::with_capacity(256),
            sent_inert: BTreeSet::new(),
            sent_entry_nodes: BTreeSet::new(),
            #[cfg(all(exact_native, exact_scene_admission))]
            sent_scopes: HashMap::new(),
            #[cfg(any(
                exact_dynamic_colours,
                all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
            ))]
            dynamic_colours: dynamic_colours::DynamicColourState::default(),
            gesture_nodes: BTreeSet::new(),
            prev_gesture_styles: HashMap::new(),
            dynamic_test_ids,
            test_ids: HashMap::new(),
            delta_buf: Vec::with_capacity(16 * 1024),
            #[cfg(all(exact_native, any(exact_exit_motion, not(target_os = "android"))))]
            leaving: Vec::new(),
            dark,
            #[cfg(any(test, exact_screen_turn, exact_android_large_text))]
            screen_turn: preferences & window::SCREEN_SAMPLE,
            #[cfg(any(exact_sounds, not(target_os = "android")))]
            sounds: Default::default(),
            #[cfg(any(exact_app_scheme, not(exact_core_product)))]
            app_scheme: app_scheme::AppScheme::new(dark),
            pending_theme_refresh: false,
            flight: FlightState::Idle,
            next_flight_seq: 0,
            need_whole_delta: false,
            take_failed: false,
            #[cfg(any(exact_back_fence, not(target_os = "android")))]
            snapshot_back_top: None,
            #[cfg(any(exact_back_fence, not(target_os = "android")))]
            snapshot_back_popped: Vec::new(),
            #[cfg(any(exact_back_fence, not(target_os = "android")))]
            snapshot_col_rects: Vec::new(),
            #[cfg(all(not(exact_native), any(exact_back_fence, not(target_os = "android"))))]
            snapshot_selected_orders: None,
            #[cfg(all(exact_native, any(exact_back_fence, not(target_os = "android"))))]
            snapshot_back_guarded: false,
            #[cfg(all(exact_native, any(exact_page_keyframes, not(target_os = "android"))))]
            snapshot_page_motion: Default::default(),
            #[cfg(any(not(exact_core_product), exact_clock, exact_wall_clock))]
            deadline,
            #[cfg(any(exact_wall_clock, not(exact_core_product)))]
            wall_clock,
            #[cfg(any(test, exact_android_diagnostics))]
            next_report: 0,
            #[cfg(any(test, exact_android_diagnostics))]
            next_line: 0,
            error: errors.join("; "),
            #[cfg(all(feature = "tier2-text", exact_tier2_text))]
            tier2_delta: tier2_text::Tier2DeltaState::default(),
            #[cfg(all(exact_native, exact_video))]
            live_videos: BTreeSet::new(),
            #[cfg(all(exact_native, exact_audio))]
            sent_audio: Vec::new(),
            #[cfg(exact_vectors)]
            live_vectors: BTreeSet::new(),
            #[cfg(feature = "ibex-carrier")]
            ibex: carrier,
            #[cfg(exact_activities)]
            activity_sends: Vec::new(),
            #[cfg(exact_local_calls)]
            local_calls: Default::default(),
            #[cfg(all(feature = "data-actor", exact_local_calls))]
            data_actor: inputs.data_actor.map(data_actor::Actor::new),
            #[cfg(all(exact_app_http, feature = "ibex-carrier", exact_local_calls))]
            app_http: Default::default(),
            #[cfg(exact_app_library)]
            app_libraries: Default::default(),
            #[cfg(all(exact_native, exact_transforms))]
            live_transforms: BTreeSet::new(),
            #[cfg(all(exact_native, exact_gradients))]
            gradient_schemes: BTreeMap::new(),
            #[cfg(all(exact_native, exact_markdown_labels))]
            atom_schemes: BTreeMap::new(),
            #[cfg(all(exact_native, exact_field_decorations))]
            decoration_schemes: BTreeMap::new(),
            #[cfg(all(exact_native, exact_backdrop_blur))]
            sent_backdrops: Vec::new(),
            #[cfg(all(exact_native, exact_hrefs))]
            snapshot_auth_epoch,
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
            host_commands: Vec::new(),
            #[cfg(exact_motion_transaction)]
            still: false,
            #[cfg(exact_motion_results)]
            awaited: Vec::new(),
            #[cfg(all(exact_native, exact_dialogs))]
            dialogs: dialogs::DialogHostState {
                dialog_commands_enabled,
                ..Default::default()
            },
            #[cfg(all(exact_native, exact_native_views))]
            live_native_views: BTreeSet::new(),
            #[cfg(all(exact_native, exact_native_views))]
            live_native_view_flags: BTreeMap::new(),
            #[cfg(all(exact_native, exact_native_views))]
            native_view_colours: BTreeMap::new(),
            #[cfg(all(exact_native, exact_geometry_observers))]
            sizes: Default::default(),
            #[cfg(all(exact_native, any(exact_android_surfaces, exact_android_world, test)))]
            shown_surfaces: Vec::new(),
            #[cfg(test)]
            seed_drop_quiet_interval: false,
            #[cfg(test)]
            seed_ignore_dark: false,
            #[cfg(test)]
            seed_ignore_colour_scope: false,
            #[cfg(test)]
            seed_force_full_delta: false,
            seed_eager_ack: false,
            seed_skip_encoder_reset_on_refuse: false,
        };
        session.pump_loader(0);
        Ok(session)
    }

    pub fn last_error(&self) -> &str {
        &self.error
    }

    #[cfg(any(test, target_os = "android", exact_android_open_url))]
    pub(crate) fn take_error(&mut self) -> String {
        std::mem::take(&mut self.error)
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn roots(&self) -> &[u32] {
        &self.roots
    }

    /// Update the system's colour scheme (`true` = dark, `false` = light).
    /// Returns `true` if it changed and the app accepted it.
    pub fn set_dark(&mut self, dark: bool) -> bool {
        self.set_dark_at(dark, 0)
    }

    fn set_dark_at(&mut self, dark: bool, now_ms: u64) -> bool {
        #[cfg(test)]
        if self.seed_ignore_dark {
            return false;
        }
        #[cfg(any(exact_app_scheme, not(exact_core_product)))]
        let current = self.app_scheme.system_dark;
        #[cfg(not(any(exact_app_scheme, not(exact_core_product))))]
        let current = self.dark;
        if current == dark {
            return false;
        }
        if VIEWPORT_SCHEME {
            let current = self.engine.viewport_sample().preferences;
            let next = (current & !DARK) | if dark { DARK } else { 0 };
            if !self.update_preferences(next, "colour scheme", now_ms) {
                return false;
            }
        }
        #[cfg(any(exact_app_scheme, not(exact_core_product)))]
        {
            self.app_scheme.system_dark = dark;
            self.follow_app_scheme();
        }
        #[cfg(not(any(exact_app_scheme, not(exact_core_product))))]
        self.draw_in(dark);
        true
    }

    fn draw_in(&mut self, dark: bool) {
        self.dark = dark;
        if !self.roots.is_empty() {
            self.pending_theme_refresh = true;
        }
    }

    fn update_preferences(&mut self, next: u32, name: &str, now_ms: u64) -> bool {
        let verdict = self.engine.resize_preferences(next);
        if let Some(error) = resize_error(&self.engine, name, verdict) {
            self.error = error;
            return false;
        }
        // A preference can change requests or timers without changing the scene.
        self.pump_loader(now_ms);
        true
    }

    /// Post and run a press interaction against a displayed node.
    /// Routes declarative `<dialog>` invokers (`commandfor` / `command`) and dialog action buttons
    /// (`Table::DialogPart` `part == 4`) through native dialog semantics matching `Dialogs.swift`.
    pub fn press(&mut self, revision: u64, node: u32, generation: u32, now_ms: u64) -> bool {
        if !self
            .snapshot
            .accepts_target(&Target::new(revision, node, generation))
        {
            return false;
        }
        #[cfg(all(exact_native, exact_dialogs))]
        if let Some(handled) =
            self.try_press_dialog(Target::new(revision, node, generation), "", now_ms)
        {
            return handled;
        }
        #[cfg(all(exact_native, exact_android_toggles))]
        let changed = crate::fields::checked(&self.snapshot, node).is_some()
            && self.toggle_control(Target::new(revision, node, generation), now_ms);
        #[cfg(all(exact_native, not(exact_android_toggles)))]
        let changed = false;
        let event = Event::Press { node };
        #[cfg(exact_native)]
        {
            self.run_displayed(revision, generation, event.into(), now_ms, true) || changed
        }
        #[cfg(not(exact_native))]
        {
            self.post_one(event, now_ms)
        }
    }

    #[cfg(exact_native)]
    fn run_displayed(
        &mut self,
        revision: u64,
        generation: u32,
        input: exact_engine_api::ShownInput,
        now_ms: u64,
        _activates: bool,
    ) -> bool {
        if exact_engine_api::ShownInputs::post_shown(
            core(&mut self.engine),
            self.shown_identity,
            revision,
            generation,
            input,
        ) != Verdict::Queued
        {
            return false;
        }
        let v = self.drain_engine();
        #[cfg(exact_local_calls)]
        if _activates {
            self.activate_input(v);
        }
        self.pump_loader(now_ms);
        matches!(v, Verdict::Accepted | Verdict::Idle)
    }

    /// Post and run a text edit against a displayed input node.
    pub fn text(
        &mut self,
        revision: u64,
        node: u32,
        generation: u32,
        value: String,
        now_ms: u64,
    ) -> bool {
        #[cfg(exact_native)]
        let secure = self
            .snapshot
            .row::<FieldHints>(node)
            .is_some_and(|(h, _)| h.secure != 0);
        #[cfg(not(exact_native))]
        let secure = false;
        self.text_with_capture(revision, node, generation, value, secure, now_ms)
    }

    /// Post and run a text edit with UI-captured password privacy (`LLP 1246.000` D3).
    pub fn text_with_capture(
        &mut self,
        revision: u64,
        node: u32,
        generation: u32,
        value: String,
        secure_at_capture: bool,
        now_ms: u64,
    ) -> bool {
        if !self
            .snapshot
            .accepts_target(&Target::new(revision, node, generation))
        {
            #[cfg(all(exact_native, exact_dialogs))]
            self.dialogs.note_text(&self.snapshot, node, false);
            return false;
        }
        #[cfg(exact_native)]
        {
            #[cfg(exact_select_control)]
            if let Some(choices) = exact_core_engine::forms::Choices::read(&self.snapshot, node) {
                let Some(choice) = crate::fields::shown_option(&choices, &value) else {
                    return false;
                };
                #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
                if matches!(self.engine, ActiveEngine::Kept(_)) {
                    self.drain_engine();
                    if !matches!(self.engine.choice_target(node, choice), Ok(Some(_))) {
                        return false;
                    }
                    let target = Target::new(revision, node, generation);
                    return self.collection_control(target, &choice.value, now_ms);
                }
                return self.edit_control(now_ms, |engine| engine.choose(node, choice));
            }
            let input = exact_engine_api::ShownInput::text(node, value, secure_at_capture);
            let accepted = self.run_displayed(revision, generation, input, now_ms, false);
            #[cfg(exact_dialogs)]
            self.dialogs.note_text(&self.snapshot, node, accepted);
            accepted
        }
        #[cfg(not(exact_native))]
        {
            let _ = secure_at_capture;
            if self.engine_mut().post(Event::Text { node, text: value }) != Verdict::Queued {
                return false;
            }
            let v = self.drain_engine();
            self.pump_loader(now_ms);
            matches!(v, Verdict::Accepted | Verdict::Idle | Verdict::Dropped)
        }
    }

    #[cfg(all(exact_native, exact_android_toggles))]
    fn toggle_control(&mut self, target: Target, now_ms: u64) -> bool {
        use exact_core_engine::forms::ControlEdit;
        #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
        if matches!(self.engine, ActiveEngine::Kept(_)) {
            self.drain_engine();
            let Some(exact_core_engine::forms::FormState::Toggle { checked, .. }) =
                self.engine.form_state(target.node)
            else {
                return false;
            };
            return self.collection_control(target, &(!checked).to_string(), now_ms);
        }
        self.edit_control(now_ms, |engine| {
            engine.edit_control(target.node, ControlEdit::Toggle)
        })
    }

    /// Run a control's `input` and then its `change`. False if nothing listens.
    #[cfg(all(exact_native, any(exact_select_control, exact_android_toggles)))]
    fn edit_control(
        &mut self,
        now_ms: u64,
        edit: impl FnOnce(&mut ActiveEngine) -> Result<bool, String>,
    ) -> bool {
        self.drain_engine();
        let edited = edit(self.engine_mut()) == Ok(true);
        #[cfg(exact_local_calls)]
        if edited {
            self.local_calls.activate(None);
        }
        self.pump_loader(now_ms);
        edited
    }

    /// Post and run a field submit (`Event::Submit`) against a displayed submittable field
    /// (`LLP 1172.015` E9, `LLP 1246.000` D3).
    pub fn submit(&mut self, revision: u64, node: u32, generation: u32, now_ms: u64) -> bool {
        #[cfg(exact_native)]
        {
            let target = Target::new(revision, node, generation);
            if !self.snapshot.accepts_target(&target) || !self.snapshot.field_accepts_submit(node) {
                return false;
            }
            let identity = self.shown_identity;
            if exact_engine_api::ShownInputs::post_shown(
                core(&mut self.engine),
                identity,
                revision,
                generation,
                exact_engine_api::ShownInput::from(Event::Submit { target }),
            ) != Verdict::Queued
            {
                return false;
            }
            let v = self.drain_engine();
            #[cfg(exact_local_calls)]
            self.activate_input(v);
            self.pump_loader(now_ms);
            v == Verdict::Accepted
        }
        #[cfg(not(exact_native))]
        {
            let _ = (revision, node, generation, now_ms);
            false
        }
    }

    /// Whether a text edit for `(revision, node, generation)` is still waiting in the engine
    /// queue (`LLP 1172.015` E9, `LLP 1246.000` D3).
    pub fn field_edit_queued(&self, revision: u64, node: u32, generation: u32) -> bool {
        self.engine
            .field_edit_queued(Target::new(revision, node, generation))
    }

    /// Run the actions of a key. `true` when one of them called `preventDefault()`.
    #[cfg(all(exact_native, exact_key_routes))]
    pub fn key(
        &mut self,
        revision: u64,
        node: u32,
        generation: u32,
        key: String,
        now_ms: u64,
    ) -> bool {
        let kind = NativeEvent::Key as u32;
        self.native_event(revision, node, generation, kind, key, now_ms)
            && self.engine.native_decision().allowed == 0
    }

    /// Post and run a captured-shown native event (including gesture commits, `LLP 1215.003` D3).
    pub fn native_event(
        &mut self,
        revision: u64,
        node: u32,
        generation: u32,
        wire_kind: u32,
        value: String,
        now_ms: u64,
    ) -> bool {
        if wire_kind == SCROLL_ENDED {
            // The canvas holds `f32`. Read as `f64`, 1181.3 would differ from the movement's last
            // report and run `scroll` again.
            let read = |text: &str| text.parse::<f32>().ok().map(f64::from);
            let Some((offset, maximum)) = value
                .split_once('/')
                .and_then(|(offset, maximum)| read(offset).zip(read(maximum)))
            else {
                return false;
            };
            // The movement's last report can have published a revision the canvas has not shown.
            let h = self.snapshot.header;
            let at = Target::new(h.revision, node, generation);
            let (record, value) = exact_engine_api::scroll_observation(
                h.session,
                h.generation,
                at,
                offset,
                maximum,
                true,
            );
            return self.post_one(Event::Observed { record, value }, now_ms);
        }
        // How a reveal or an awaited motion ended: its ticket, a space and the outcome. The ticket
        // names a reveal, whatever revision the canvas shows by now. A motion ended in `revision`,
        // and a later one can have turned it around.
        #[cfg(all(exact_native, any(not(exact_core_product), exact_reveal_results)))]
        if wire_kind == NativeEvent::RevealEnd as u32 {
            let Some((ticket, outcome)) = value.split_once(' ') else {
                return false;
            };
            let Ok(request) = ticket.parse() else {
                return false;
            };
            let shown = self.snapshot.header.revision;
            let motion = cfg!(exact_motion_results) && matches!(outcome, "finished" | "cancelled");
            let seen = if motion { revision } else { shown };
            let event = Event::Native {
                target: Target::new(seen, node, generation),
                kind: NativeEvent::RevealEnd,
                request,
                value: outcome.into(),
            };
            return self.run_displayed(shown, generation, event.into(), now_ms, false);
        }
        #[cfg(exact_native)]
        {
            let target = Target::new(revision, node, generation);
            // The host adds this bit to a text that its field hid when the person left it.
            const HIDDEN_TEXT: u32 = 1 << 8;
            let request = u64::from(wire_kind & HIDDEN_TEXT != 0);
            let Some(kind) = NativeEvent::of(wire_kind & !HIDDEN_TEXT) else {
                return false;
            };
            #[cfg(exact_context_events)]
            if kind == NativeEvent::Contextmenu {
                return self.context_press(target, value, now_ms);
            }
            let press =
                cfg!(exact_press_detail) && kind == NativeEvent::Activate && !value.is_empty();
            if press {
                if !self.snapshot.accepts_target(&target) {
                    return false;
                }
                #[cfg(exact_dialogs)]
                if let Some(handled) = self.try_press_dialog(target, &value, now_ms) {
                    return handled;
                }
            }
            // A source can change in place without renewing the node generation.
            // Other captured inputs may legitimately refer to an older revision.
            #[cfg(not(all(
                exact_canvas_images,
                any(exact_android_image_events, not(exact_core_product))
            )))]
            let image = false;
            #[cfg(all(
                exact_canvas_images,
                any(exact_android_image_events, not(exact_core_product))
            ))]
            let image = matches!(kind, NativeEvent::ImageError | NativeEvent::Load)
                && self
                    .snapshot
                    .item(node)
                    .is_some_and(|item| item.node.kind == exact_scene::Kind::Image as u32);
            if image && (revision != self.snapshot.header.revision || self.has_pending_revision()) {
                return false;
            }
            #[cfg(all(
                exact_dialogs,
                exact_android_canvas,
                any(exact_canvas_pans, not(exact_core_product))
            ))]
            let (kind, value) = {
                use exact_scene::NativeEvent::{Pan, PanCancel, PanRelease};
                // A deferred request can run callbacks. Validate the sample before consuming it.
                if matches!(kind, Pan | PanRelease)
                    && (!self.dialogs.deferred_invokers.is_empty()
                        || self.dialogs.blocks_background_node(&self.snapshot, node))
                {
                    let Some(captured) = self.engine.pan_before_dialog(target, kind, &value) else {
                        return false;
                    };
                    if !self.dialogs.blocks_background_node(&self.snapshot, node)
                        && !self.invoker_changes_stack(now_ms)
                    {
                        (kind, value)
                    } else if captured {
                        (PanCancel, String::new())
                    } else {
                        return false;
                    }
                } else {
                    (kind, value)
                }
            };
            let ev = Event::Native {
                target,
                kind,
                request,
                value,
            };
            #[cfg(all(
                exact_android_canvas,
                any(exact_canvas_pans, exact_android_image_events, not(exact_core_product))
            ))]
            if image
                || (cfg!(any(exact_canvas_pans, not(exact_core_product)))
                    && matches!(
                        kind,
                        NativeEvent::Pan | NativeEvent::PanRelease | NativeEvent::PanCancel
                    ))
            {
                let posted = exact_engine_api::ShownInputs::post_shown(
                    core(&mut self.engine),
                    self.shown_identity,
                    revision,
                    generation,
                    ev,
                );
                // Earlier timer work may refuse a turn while the callback itself was accepted.
                let accepted = posted == Verdict::Queued
                    && self.drain_engine() != Verdict::Idle
                    && self.engine.last_dispatch_verdict() == Verdict::Accepted;
                #[cfg(all(exact_dialogs, any(exact_canvas_pans, not(exact_core_product))))]
                if !image {
                    self.engine.set_pan_shows(&[]);
                }
                if posted == Verdict::Queued {
                    self.pump_loader(now_ms);
                }
                return accepted;
            }
            let accepted = self.run_displayed(revision, generation, ev.into(), now_ms, press);
            #[cfg(exact_dialogs)]
            if matches!(kind, NativeEvent::ControlChange | NativeEvent::MarkedInput) {
                self.dialogs.note_text(&self.snapshot, node, accepted);
            }
            accepted
        }
        #[cfg(not(exact_native))]
        {
            let _ = (revision, node, generation, wire_kind, value, now_ms);
            false
        }
    }

    /// Post and run a scroll offset update for a scroll or list container.
    pub fn scroll(&mut self, node: u32, offset: f64, now_ms: u64) -> bool {
        let event = Event::Scroll {
            node,
            motion: ScrollMotion::Offset(offset),
            // The engine replaces the maximum with its own.
            position: Some(ScrollPosition {
                offset,
                maximum: offset,
            }),
        };
        self.post_one(event, now_ms)
    }

    /// Post and run a back navigation event, refusing while a native dialog is open or opening.
    /// Returns `true` iff the Back turn itself was accepted (ignoring any unrelated due-timer
    /// refusal in the same turn).
    pub fn back(&mut self, now_ms: u64) -> bool {
        if !self.no_open_dialogs() || self.engine_mut().post_back_fenced(None) != Verdict::Queued {
            return false;
        }
        self.finish_back(now_ms)
    }

    /// Outgoing visit for the current stack pop or opted-in tab switch.
    pub fn back_top_visit(&self) -> Option<u64> {
        self.engine().back_top_visit()
    }

    /// True when no native dialog is open or pending presentation on this session.
    pub(crate) fn no_open_dialogs(&self) -> bool {
        #[cfg(all(exact_native, exact_dialogs))]
        return self.dialogs.open.is_empty()
            && !self.dialogs.has_pending_open()
            && !self.engine.has_pending_dialog_show();
        #[cfg(not(all(exact_native, exact_dialogs)))]
        true
    }

    /// Post and run a back navigation event fenced at engine dispatch time to `expected_visit`
    /// (after auth-fence sync and due work), refusing when a native dialog is open or opening.
    /// Returns `true` iff the Back turn itself was accepted.
    pub fn back_if_visit(&mut self, expected_visit: u64, now_ms: u64) -> bool {
        if !self.no_open_dialogs()
            || self.engine().back_top_visit() != Some(expected_visit)
            || self.engine_mut().post_back_fenced(Some(expected_visit)) != Verdict::Queued
        {
            return false;
        }
        self.finish_back(now_ms)
    }

    #[inline(always)]
    fn finish_back(&mut self, now_ms: u64) -> bool {
        let _verdict = self.drain_engine();
        #[cfg(any(exact_back_fence, exact_dialogs))]
        let _verdict = self.engine.last_dispatch_verdict();
        let accepted = _verdict == Verdict::Accepted;
        self.pump_loader(now_ms);
        accepted
    }

    /// Update viewport dimensions and safe-area insets.
    pub fn resize(&mut self, viewport: Viewport, insets: SafeAreaInsets, now_ms: u64) -> bool {
        #[cfg(exact_native)]
        let v = self.engine_mut().resize_with_insets(viewport, insets);
        #[cfg(not(exact_native))]
        let v = {
            let _ = insets;
            self.engine_mut().resize(viewport)
        };
        if let Some(error) = resize_error(&self.engine, "resize", v) {
            self.record_resize_error(error);
        }
        self.pump_loader(now_ms);
        v == Verdict::Accepted
    }

    /// Whether the plan declares `viewport-fit="cover"`: its content then spans the whole
    /// window and pads itself with `env(safe-area-inset-*)`; otherwise the host lays it out
    /// inside the safe area, as every host does.
    pub fn viewport_cover(&self) -> bool {
        #[cfg(exact_native)]
        return self.engine().viewport_cover();
        #[cfg(not(exact_native))]
        true
    }

    /// Query the quiet scroll interval `[lo, hi]` where scroll reports need not wake the engine.
    pub fn quiet_interval(&self, node: u32) -> Option<(f32, f32)> {
        #[cfg(test)]
        if self.seed_drop_quiet_interval {
            return None;
        }
        self.engine().scroll_quiet_interval(node).map(|(lo, hi)| {
            // Far down a list, the nearest 32-bit offset can lie outside the interval.
            let (from, to) = (lo as f32, hi as f32);
            (
                if f64::from(from) < lo {
                    from.next_up()
                } else {
                    from
                },
                if f64::from(to) > hi {
                    to.next_down()
                } else {
                    to
                },
            )
        })
    }

    /// The same for a canvas that asks between two scenes. The next scene then carries the
    /// interval only if it differs from this one.
    pub fn hand_quiet_interval(&mut self, node: u32) -> Option<(f32, f32)> {
        let quiet = self.quiet_interval(node);
        if let Some(sent) = self.prev_quiet.get_mut(&node) {
            (sent.0, sent.1) = quiet.unwrap_or((f32::INFINITY, f32::NEG_INFINITY));
        }
        quiet
    }

    /// Publish a newer bounded JSON snapshot for a named embedded surface
    /// (e.g. `exactSurface("world")` in `apps/plant-life`, LLP 1221.000 D4.3).
    pub fn set_surface_record(&mut self, name: &str, json: &str) -> bool {
        matches!(
            self.engine.set_surface_record(name, Some(json)),
            Verdict::Accepted
        )
    }

    /// Pop the next queued Contract `postMessage(text, target)` command in FIFO order.
    pub fn take_surface_message(&mut self) -> Option<(String, String)> {
        self.engine
            .pop_surface_message()
            .map(|msg| (msg.target, msg.text))
    }

    /// Drain committed clipboard writes from the engine in action order (hostless test helper).
    #[doc(hidden)]
    pub fn take_clipboard_writes_for_test(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.engine
            .take_clipboard_writes(|text| out.push(text.to_owned()));
        out
    }
}

#[cfg(test)]
mod dynamic_colours_tests;
#[cfg(test)]
mod tests;

#[cfg(any(test, exact_android_diagnostics, exact_root_settings, exact_sounds))]
fn log_warning(warning: Option<String>) {
    let Some(line) = warning else { return };
    #[cfg(target_os = "android")]
    {
        use std::ffi::{c_char, CString};
        #[link(name = "log")]
        unsafe extern "C" {
            fn __android_log_write(priority: i32, tag: *const c_char, text: *const c_char) -> i32;
        }
        let text = CString::new(line).unwrap();
        // The tag and message stay live through Android's synchronous write.
        unsafe { __android_log_write(5, c"Exact".as_ptr(), text.as_ptr()) };
    }
    #[cfg(not(target_os = "android"))]
    eprintln!("{line}");
}

#[cfg(any(test, exact_android_diagnostics))]
fn last_layout_error(engine: &ActiveEngine, index: u64) -> Option<String> {
    let last = index + 1 == engine.next_turn_index();
    last.then(|| engine.layout_error()).flatten()
}

/// Why the engine refused the action of a turn. One that it runs again later is not refused, and
/// an event that nothing listens to has no action, such as the press of a switch after its `change`.
#[cfg(any(test, exact_android_diagnostics))]
fn turn_refusal(engine: &ActiveEngine, index: u64) -> Option<String> {
    use exact_core_plan::{ActionError, EventError::MissingHandler};
    let refused = engine.action_refusal(index).filter(|r| !r.retry)?;
    if matches!(refused.error, ActionError::Event(MissingHandler(_))) {
        return None;
    }
    last_layout_error(engine, index).or_else(|| Some(refused.message(engine.plan())))
}

#[cfg(any(test, exact_android_diagnostics))]
fn turn_warning(engine: &ActiveEngine, index: u64) -> Option<String> {
    let key = engine.refusal(index)?;
    let plan = engine.plan();
    let reason = engine.action_refusal(index);
    let action = reason
        .and_then(|r| r.action)
        .map_or("action", |id| plan.str(plan.action(id).name));
    if let Some(error) = last_layout_error(engine, index) {
        return Some(error);
    }
    style_warning(action, key).or_else(|| style_warning(action, &reason?.message(plan)))
}

#[cfg(any(test, exact_android_diagnostics))]
fn style_warning(action: &str, reason: &str) -> Option<String> {
    let repair = style_repair(reason)?;
    let action = action.replace(['\0', '\r', '\n'], " ");
    Some(format!("{action} refused. {repair}"))
}

#[cfg(any(test, exact_android_diagnostics))]
impl Session {
    /// The warnings for the styles left unset since the last call.
    fn unset_warnings(&mut self) -> impl Iterator<Item = String> {
        let lines = core(&mut self.engine).journal_since(&mut self.next_line);
        lines.into_iter().filter_map(|line| unset_warning(&line))
    }
}

/// The warning for a journal line about a style whose value the engine left out. It omits the value.
#[cfg(any(test, exact_android_diagnostics))]
fn unset_warning(line: &str) -> Option<String> {
    let (_, invalid) = line.strip_suffix("; unset")?.split_once(": invalid ")?;
    let (name, _) = invalid.split_once(" value")?;
    let repair = style_repair(&format!("Invalid `{name}` binding "));
    let repair = repair.unwrap_or("Check the computed value and its units.");
    Some(format!("`{name}` left unset. {repair}"))
}

#[cfg(any(test, exact_android_diagnostics))]
fn style_repair(reason: &str) -> Option<&'static str> {
    let repair = if let Some(key) = exact_core::layout_seam::LayoutRefusalKey::named(reason) {
        key.fix()
    } else if reason.starts_with("Invalid `animation` binding ")
        || reason.contains("\"animation.unreadable\":")
    {
        "Android cannot read this animation. Spell the complete string as a literal or an arm of a closed choice."
    } else if reason.starts_with("Invalid `background-image` binding ")
        || reason.contains("\"background-image.unreadable\":")
    {
        "Write the complete background-image gradient as a literal or an arm of a closed choice."
    } else if reason.starts_with("Invalid `border-width-") {
        "Use a number or a pixel length such as 1px for border-width."
    } else if reason.starts_with("Invalid `z-index` binding ") {
        "Use an integer or auto for z-index."
    } else {
        return None;
    };
    Some(repair)
}

/// Bit 6 is field-only on inputs. Images use it to request the file dimensions.
pub const FLAG_IMAGE_SIZE: u32 = exact_scene::flag::FIELDLITERAL;

#[cfg(all(
    exact_canvas_images,
    any(exact_android_image_sizes, not(target_os = "android"))
))]
impl Session {
    /// Each record is five little-endian words and the UTF-8 source they name.
    /// Validate the whole frame before handing it to layout in one turn.
    pub fn image_sizes(&mut self, revision: u64, bytes: &[u8]) -> Verdict {
        let mut sizes = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let Some((header, tail)) = rest.split_first_chunk::<20>() else {
                return Verdict::AppRefused;
            };
            let word = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
            let count = word(16);
            let Some(next) = tail.get(count as usize..) else {
                return Verdict::AppRefused;
            };
            sizes.push(exact_scene::NaturalImageSize {
                session: self.snapshot.header.session,
                revision,
                node: word(0),
                generation: word(4),
                source_offset: (bytes.len() - tail.len()) as u32,
                source_count: count,
                width: word(8) as f32,
                height: word(12) as f32,
            });
            rest = next;
        }
        self.engine.image_sizes_raw(&self.snapshot, &sizes, bytes)
    }
}
