//! Select a catalogue session or compile the links for a dedicated product (LLP 1190 C8).
pub use super::core_archive::*;
use super::*;

const BUNDLED_PLAN: &str = include_str!("../../../swift/BundledPlan.swift");

/// The frameworks of the inline text.
pub(super) const TEXT: [&str; 2] = ["CoreText", "CoreFoundation"];

#[path = "watch_state.rs"]
mod watch_state;
#[path = "widgets/values.rs"]
mod widget_values;

#[derive(Debug)]
/// A product with a session archive of its own: Hello on the incremental core, the same
/// build with the current engine in the core's place, or the stampable `dev-device` host
/// linked against `exact_core_link::apple_window(false, images)` (LLP 1242 D2.2).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Own {
    Core,
    Seed,
    Tier2,
    DynamicCore,
}

impl Own {
    /// What names the product apart from the default one: its directory and identifier,
    /// and the build option that asks for it.
    fn suffix(self, observed: bool) -> &'static str {
        match (self, observed) {
            (Self::Core, false) => "-core",
            (Self::Seed, false) => "-core-seed",
            (Self::Tier2, false) => "-tier2",
            (Self::DynamicCore, _) => "-dev-device",
            (Self::Core, true) => "-core-observed",
            (Self::Seed, true) => "-core-seed-observed",
            (Self::Tier2, true) => "-tier2-observed",
        }
    }
}

#[derive(Debug)]
/// What a build holds of a product with a session archive of its own: which of the pair
/// it is, if either, whether it reports the host's launch mark on a device, and the core
/// links generated for its plan.
#[derive(Default)]
pub(super) struct Selected {
    pub(super) module_host: bool,
    pub(super) phone: bool,
    pub(super) embedded: bool,
    /// The module host stays on this machine ([`push_quick`]).
    pub(super) quick: bool,
    pub(super) account_files: bool,
    pub(super) packages: super::native_views::local::Packages,
    pub(super) config: CoreArchivePlan,
    development: bool,
    text_root: bool,
    own: Option<Own>,
    /// Whether this is the second link of a pair, observed even on device.
    pub(super) observed: bool,
    stress_lab: bool,
    /// The manifest declares `background_tasks`: the app links `ExactBackgroundAdapter` and
    /// `apple/background/BackgroundHost.swift` (`LLP 1266.003`).
    pub(super) background_tasks: bool,
    /// An activity has buttons, which run an app source as a background task does.
    pub(super) activity_presses: bool,
    /// One of them has kind `module`.
    pub(super) module_tasks: bool,
    /// The watch app that this build embeds.
    pub(super) watch: Option<contract::WatchEntry>,
    /// The app's id and the states that it sends to its watch app.
    pub(super) watch_state: Option<(String, Vec<String>)>,
    pub(super) tools: Option<widgets::tools::Tools>,
    /// The Swift with which the app reads the choices of its placed widgets.
    pub(super) placed_widgets: Option<String>,
    pub(super) links: Option<String>,
    pub(super) delivery: Option<delivery::LinkedValues>,
}

impl Options {
    pub(super) fn development(simulator: bool) -> Self {
        Self {
            development: true,
            ..Self::release(simulator)
        }
    }

    pub(super) fn release(simulator: bool) -> Self {
        Self {
            simulator,
            development: false,
            reference: false,
        }
    }
}

fn product_for(
    options: Options,
    app: &str,
    source: &Path,
    own: Own,
    observed: bool,
) -> Result<Product> {
    // The reference app links no engine: a build of it under this product's name would
    // be measured as a product it is not.
    if options.reference {
        let named = &own.suffix(false)[1..];
        return Err(Failure::usage(
            exact_diag::ids::CLI_UNEXPECTED_ARGUMENT,
            format!(
                "reference builds the engine-free reference app, which has no engine for {named} to choose; name reference or {named}, not both"
            ),
        ));
    }
    let action = if observed {
        BuildAction::LinkObserved(own)
    } else {
        BuildAction::LinkOwn(own)
    };
    options.link_standalone(app, source, action)
}

fn hello(options: Options, own: Own, observed: bool) -> Result<Product> {
    let source = products::app_source("hello");
    product_for(options, "hello", &source, own, observed)
}

/// Build hello on the incremental core (LLP 1190 C8): a second, explicit build beside the
/// default one on the current engine, under its own product name and identifier.
pub fn build_core(options: Options) -> Result<Product> {
    hello(options, Own::Core, false)
}

/// The core product's build with the current engine in the core's place: the pair its
/// bytes and launch are read against, and the link the forbidden-object gate must refuse.
#[doc(hidden)]
pub fn build_core_seed(options: Options) -> Result<Product> {
    hello(options, Own::Seed, false)
}

/// Build the Tier-2 inline text vertical slice (`apps/tier2-text/app.contract`, `LLP 1186.003` D4):
/// `exact-text` + session-local `CoreTextShaper` + `CTFontDrawGlyphs` rendering.
pub fn build_tier2(options: Options) -> Result<Product> {
    let source = products::app_source("tier2-text");
    product_for(options, "tier2-text", &source, Own::Tier2, false)
}

/// Build any app whose plan the incremental core admits whole, on the core.
pub fn build_app_core(options: Options, app: &str) -> Result<Product> {
    build_app_core_from(options, app, &products::app_source(app))
}

/// Build any app source whose plan the incremental core admits whole, on the core.
pub fn build_app_core_from(options: Options, app: &str, source: &Path) -> Result<Product> {
    product_for(options, app, source, Own::Core, false)
}

/// Link an app selected by source path, preserving the identity declared in app.json.
pub fn build_path(options: Options, app: &str, source: &Path, core: bool) -> Result<Product> {
    options.link_standalone(app, source, BuildAction::LinkPath { core, out: None })
}

/// Require an explicit identity for a standalone Simulator app.
pub fn build_simulator_app(app: &str, source: &Path) -> Result<Product> {
    Options::release(true).link_standalone(app, source, BuildAction::LinkSimulatorApp)
}

/// The paired build of any app on the current engine using the core product's own recipe.
#[doc(hidden)]
pub fn build_app_core_seed(options: Options, app: &str) -> Result<Product> {
    let source = products::app_source(app);
    product_for(options, app, &source, Own::Seed, false)
}

/// Build the stampable unsigned physical-device development host (`dev-device`,
/// `PLATFORM_IOS = 2`) on `engine/core` with `StyleColumn::Ios`, live clock, and
/// unconditional `URLSession` transport, compiled without `-D RESIDENT` (LLP 1242 D2.2).
pub fn build_dev_device() -> Result<Product> {
    hello(Options::development(false), Own::DynamicCore, false)
}

/// The pair linked again for a device with the host's launch mark compiled in, the core
/// first: release products under identifiers of their own, unsigned. The shipping pair
/// links none of it.
pub fn build_observed_pair() -> Result<[Product; 2]> {
    let device = Options::release(false);
    Ok([
        hello(device, Own::Core, true)?,
        hello(device, Own::Seed, true)?,
    ])
}

impl Selected {
    pub(super) fn link_measurements(
        &self,
        field: bool,
        origin: Option<&origin::Origin>,
        inputs: Option<CapturedInputs>,
        worker: bool,
        sources: &mut Vec<PathBuf>,
        header: &mut String,
        swift: &mut String,
    ) {
        let prefix = origin.map(origin::Origin::view_prefix);
        if self.config.native_measure {
            native_views::emit_destination(prefix, header, swift);
        }
        if field && self.config.range_frames {
            let prefix = prefix.unwrap_or_else(|| CapturedInputs::session_prefix(inputs, worker));
            range_frames::emit(prefix, header, swift);
            sources.swift(true, "swift/RangeFrames");
        }
    }

    pub(super) fn for_build(action: &BuildAction<'_>, development: bool) -> Self {
        Self {
            development,
            ..Self::of(action)
        }
    }

    pub(super) fn of(action: &BuildAction<'_>) -> Self {
        let (own, observed) = match action {
            BuildAction::ModulePreview(dir) => {
                return Self::of(&BuildAction::ModuleHost(dir, true))
            }
            BuildAction::ModuleHost(..) | BuildAction::PhoneHost => (Some(Own::DynamicCore), false),
            BuildAction::LinkInteractive(_)
            | BuildAction::LinkPhone { .. }
            | BuildAction::LinkPath { core: true, .. }
            | BuildAction::LinkPathWithDsym { .. }
            | BuildAction::SignPath { .. }
            | BuildAction::LinkSimulatorApp => (Some(Own::Core), false),
            BuildAction::LinkOwn(own) => (Some(*own), false),
            BuildAction::LinkObserved(own) => (Some(*own), true),
            #[cfg(test)]
            BuildAction::ListSwift(build, _) => return Self::of(build),
            _ => (None, false),
        };
        Self {
            own,
            phone: matches!(action, BuildAction::PhoneHost),
            module_host: matches!(action, BuildAction::ModuleHost(..)),
            embedded: matches!(action, BuildAction::Embed { .. }),
            observed,
            stress_lab: own == Some(Own::Tier2),
            quick: matches!(action, BuildAction::ModuleHost(_, true)),
            ..Self::default()
        }
    }

    /// An app with a collection links the origin archives, also where its action names the core.
    pub(super) fn leave_core(&mut self, manifest: &contract::Manifest) -> Result<()> {
        if self.watch_state.is_some() {
            manifest.admit_watch_sync(true)?;
        }
        self.own = None;
        Ok(())
    }

    /// Whether the product builds on the incremental core.
    pub(super) fn is_core(&self) -> bool {
        self.embedded || self.module_host || matches!(self.own, Some(Own::Core | Own::Tier2))
    }

    pub(super) fn supports_worker(&self) -> bool {
        self.is_core()
            && !self.has_companions()
            && !self.packages.selected()
            && !self.config.native_measure
    }

    /// Whether the product links only its plan's record.
    pub(super) fn is_record(&self) -> bool {
        self.own == Some(Own::Core) && !self.module_host
    }

    /// Whether the product selects the Tier-2 inline text stack (`LLP 1186.003` D4). The uniform
    /// renderer draws its lines, in a development host too.
    pub(super) fn is_tier2(&self) -> bool {
        self.own == Some(Own::Tier2) || self.config.uniform
    }

    fn uses_local_provider(&self, plan: &exact_plan::Plan) -> bool {
        (!self.account_files && native_views::local::has_calls(plan))
            || native_views::local::has_views(plan)
    }

    pub(super) fn select_vector_features(&mut self, plan: &exact_plan::Plan) {
        use exact_schema::NodeType::{SvgClipPath, SvgLinearGradient, SvgMask, SvgRadialGradient};
        for node in plan.nodes.iter() {
            match exact_schema::NodeType::from_wire(node.node_type) {
                Some(SvgClipPath | SvgMask) => self.config.uikit.vector_clips = true,
                Some(SvgLinearGradient | SvgRadialGradient) => {
                    self.config.uikit.vector_gradients = true
                }
                _ => {}
            }
        }
    }

    pub(super) fn select_app_providers(
        &mut self,
        plan: &exact_plan::Plan,
        manifest: &serde_json::Value,
        standalone: bool,
    ) -> std::result::Result<(), String> {
        self.config.kept_mutations = plan.has_kept_mutations();
        if self.config.picture_cache && standalone {
            self.own.get_or_insert(Own::Core);
        }
        self.select_vector_features(plan);
        self.config.uikit.push_wakes = crate::admit::push_wakes(plan, standalone)?;
        self.config.module_emissions = exact_core_plan::host_facts::foreground_events(plan);
        self.config.timer_delays = crate::selection::timer_delays(plan, self.config.any_expression);
        self.config.destructive_button = exact_core_link::plan_uses_destructive_button(plan);
        self.config.button_hints = selection::control_hints(plan);
        self.config.uikit.pointer_titles = selection::pointer_titles(plan);
        self.config.access_options = exact_core_plan::access_options(plan);
        self.config.list_rotors = exact_core_plan::list_rotors(plan);
        self.config.mac_combobox = selection::combobox(plan);
        self.config.glass_unions = exact_core_plan::glass_unions(plan);
        self.config.window_rotors = exact_core_plan::window_rotors(plan);
        self.config.accessibility_actions = exact_core_plan::accessibility_actions(plan);
        self.config.uikit.access_focus = selection::accessibility_focus(plan);
        self.config.focus_pairs = plan.reads_focus_pairs();
        self.config.access_disabled = selection::access_disabled(plan);
        self.config.show_picker = super::sharing::uses_show_picker(plan);
        self.config.url_results = exact_apple_stamp::classify::url_results(plan);
        reject_if!(standalone && self.own == Some(Own::Seed) && self.config.url_results =>
            "canOpenURL and openURL(url, id) require a UIKit archive with URL results. Build with core.".into());
        reject_if!(standalone && self.own == Some(Own::Seed) && self.config.show_picker =>
            "showPicker requires a per-app UIKit archive. Build with core instead of core-seed.".into());
        reject_if!(standalone && self.own == Some(Own::Seed) && self.config.list_marks =>
            "The core-seed archive lacks fixed views beside virtualized rows. Build with core.".into());
        self.config.uikit.shared_elements = exact_core_plan::shared_elements(plan);
        self.config.uikit.route_motion = exact_core_plan::page_motion::has_page_motion(plan);
        let per_app = standalone && !matches!(self.own, Some(Own::Seed | Own::DynamicCore));
        self.config.uikit.date_metrics = per_app && exact_apple_stamp::kinds::date_button(plan);
        self.config.uikit.checkbox = exact_core_plan::needs_checkbox(plan);
        self.config.uikit.button_metrics = per_app
            && (self.config.uikit.date_metrics
                || self.config.uikit.checkbox
                || exact_core_plan::needs_popup(plan)
                || super::button_metrics::sized(plan));
        self.config.uikit.remote_tab_icons = per_app && super::images::remote_tab_icons(plan);
        self.config.playback =
            crate::admit::playback(plan, manifest, per_app).map_err(|(_, message)| message)?;
        self.config.clipboard_writer = super::clipboard::select(plan, manifest, standalone)?;
        self.config.clipboard_html = native_views::local::needs_clipboard_sanitizer(plan);
        let tasks = manifest["background_tasks"].as_array();
        self.background_tasks =
            self.activity_presses || tasks.is_some_and(|entries| !entries.is_empty());
        self.module_tasks =
            tasks.is_some_and(|entries| entries.iter().any(|task| task["kind"] == "module"));
        reject_if!(self.background_tasks && !per_app =>
            "background_tasks and the press of live_activities require a per-app standalone UIKit product with ExactBackgroundAdapter linked".into());
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_wakelock(plan) {
            reject_if!(!standalone => message.into());
            self.config.wakelock = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_scene_capture(plan) {
            reject_if!(!per_app => message.into());
            self.config.uikit.scene_capture = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_brightness(plan) {
            reject_if!(!per_app => message.into());
            self.config.uikit.brightness = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_sounds(plan) {
            reject_if!(!per_app => message.into());
            self.config.sounds = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_reader(plan) {
            reject_if!(!per_app => message.into());
            self.config.reader = true;
            self.config.reader_fetch = !reader::illustrations(plan).is_empty();
            self.config.reader_edges = exact_core_link::reader::covered(plan);
            self.config.reader_selection = exact_core_link::reader::selection(plan);
            self.config.reader_links = !reader::listeners(plan, EventKind::Navigate).is_empty();
            self.config.reader_place = !reader::listeners(plan, EventKind::Scroll).is_empty()
                || reader::opens_at_a_place(plan);
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_editor_find(plan) {
            reject_if!(!per_app => message.into());
        }
        self.config.document_commands = reader::document_commands(plan);
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_field_decorations(plan) {
            reject_if!(!per_app => message.into());
            self.config.field_decorations = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_atom_faces(plan) {
            reject_if!(!per_app => message.into());
            self.config.inline_atoms = true;
            self.config.atom_press = exact_core_plan::atom_press(plan);
        }
        if let Some((_, message)) = exact_apple_stamp::classify::tier2_atom_faces(plan) {
            reject_if!(self.is_tier2() => message.into());
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_orientationlock(plan) {
            reject_if!(!per_app => message.into());
            self.config.uikit.orientationlock = true;
        }
        let hatches = self.packages.has_hatches() || selection::scroll_edge_bar(plan);
        self.config.uikit.hatches = hatches;
        reject_if!(hatches && !per_app =>
            "UIKit element hatches require a per-app standalone UIKit archive".into());
        let screen = self.config.screen_requests();
        if (!standalone || self.config.queries.is_none())
            && !self.config.uikit.remote_tab_icons
            && !self.config.playback.needs_own_app()
            && (!standalone || self.config.data_actor.is_empty())
            && (!standalone || self.config.event_streams.is_empty())
            && !self.config.uikit.push_wakes
            && !(standalone && self.uses_local_provider(plan))
            && !self.config.field_decorations
            && !self.config.inline_atoms
            && !hatches
            && !(standalone && self.config.clipboard_writer)
            && !(per_app && (self.config.show_picker || self.config.url_results))
            && !(standalone && self.config.geometry_observers)
            && !(standalone
                && (self.config.list_selection || self.config.list_pins || self.config.list_strip))
            && !(per_app && self.config.list_marks)
            && !screen
            && !self.config.uikit.scene_capture
            && !self.background_tasks
            && !self.config.sounds
            && !self.config.reader
            && !self.config.document_commands
            && !self.config.kept_mutations
            && !(per_app && self.config.timer_delays)
            && !(per_app && self.config.confirm_leave)
            && !self.config.uikit.button_metrics
            && !(per_app && exact_core_plan::max_zoom(plan))
            && !(per_app && exact_core_plan::text_language(plan))
            && !(per_app && exact_core_plan::inset::inset_clip(plan))
            && !(per_app && exact_core_plan::text_size_limit(plan))
            && !(per_app && exact_core_plan::decoration_ink(plan))
        {
            return Ok(());
        }
        match self.own {
            None => self.own = Some(Own::Core),
            Some(Own::Core | Own::Tier2) => {}
            Some(Own::DynamicCore) if self.module_host => {}
            Some(Own::Seed | Own::DynamicCore) => {
                return Err(
                    "Swift providers require a per-app core or Tier-2 UIKit archive".into(),
                );
            }
        }
        Ok(())
    }

    pub(super) fn configure_plan_providers(
        &mut self,
        plan: &exact_plan::Plan,
        manifest: &serde_json::Value,
        (has_canvas, resident, origin): (bool, bool, bool),
    ) -> Result<()> {
        reject_if!(has_canvas && self.watch_state.is_some() =>
            "An iOS app with its own Canvas drawer cannot sync watch state. Remove watch.sync from app.json or remove the drawer.".into());
        super::native_views::configure(&mut self.packages, has_canvas, resident)?;
        if self.module_host {
            self.packages.enable_installed_abi();
        }
        self.config.native_measure = self.packages.measures_native_views();
        self.config.uikit.control_focus =
            self.links_every_reader(resident) || selection::keyboard_controls(plan, false);
        self.config.uikit.control_events =
            self.links_every_reader(resident) || selection::control_events(plan);
        self.config.choice_keys = self.links_every_reader(resident) || selection::choice_keys(plan);
        self.config.apple_backdrop =
            super::scene_headers::holds_backdrops(plan, self.links_every_reader(resident));
        self.config.backdrop_colour = self.links_every_reader(resident)
            || exact_core_plan::backdrops::names_colour(plan, "ios");
        self.config.platform_paint =
            self.links_every_reader(resident) || exact_core_plan::uses_platform_paint(plan, "ios");
        self.config.popover_side =
            resident || self.is_dynamic_core() || selection::popover_side(plan);
        self.config.modal_panels =
            resident || self.is_dynamic_core() || selection::modal_panels(plan);
        self.config.text_popover =
            resident || self.is_dynamic_core() || selection::text_popover(plan);
        self.config.popover_anchor =
            resident || self.is_dynamic_core() || selection::popover_anchor(plan);
        self.config.popover_rect =
            resident || self.is_dynamic_core() || selection::popover_rect(plan);
        self.config.shared_labels =
            resident || self.is_dynamic_core() || selection::shared_labels(plan);
        self.config.uikit.hover_pointer =
            resident || self.is_dynamic_core() || hover_look::pointer(plan);
        self.config.hover_look =
            resident || self.is_dynamic_core() || exact_core_plan::hover_looks(plan);
        self.config.focus_look = self.links_every_reader(resident) || selection::focus_look(plan);
        self.config.scroll_zoom =
            resident || self.is_dynamic_core() || exact_core_plan::max_zoom(plan);
        self.config.scroll_clip =
            resident || self.is_dynamic_core() || exact_core_plan::scroll_clip_margin(plan);
        self.config.load_sizes =
            self.links_every_reader(resident) || exact_core_plan::load_sizes(plan);
        self.config.box_edges = resident || self.is_dynamic_core() || selection::box_edges(plan);
        self.config.box_transforms = !has_canvas
            && (resident || self.is_dynamic_core() || exact_core_link::plan_uses_box_lists(plan));
        self.config.list_transitions = self.config.box_transforms
            && (resident
                || self.is_dynamic_core()
                || exact_core_plan::presentation::uses_list_transition(plan));
        self.config.image_fade =
            resident || self.is_dynamic_core() || exact_core_plan::image_fade(plan);
        self.config.background_layers =
            resident || self.is_dynamic_core() || selection::background_layers(plan);
        let uikit = !has_canvas && !origin && standalone_drawing(manifest);
        let confirms_leave = exact_core_plan::confirms_leave(plan);
        if !uikit && confirms_leave {
            let (reason, remedy) = crate::admit::CONFIRM_LEAVE_REFUSAL;
            return Err(format!("{reason} {remedy}").into());
        }
        self.config.confirm_leave = uikit && (self.links_every_reader(resident) || confirms_leave);
        let choice = exact_apple_stamp::classify::unlinked_pane_choice(plan);
        self.config.pane_choice = resident || self.is_dynamic_core() || choice.is_some();
        if !uikit {
            if let Some((_, message)) = exact_apple_stamp::classify::unlinked_visible_visits(plan) {
                return Err(message.into());
            }
        }
        self.config.visible_visits = self.links_every_reader(resident)
            || exact_core_plan::host_facts::reads_visible_visits(plan);
        self.config.uikit.positions = !has_canvas && !resident && keyed_translation(plan);
        self.config.glass_availability =
            self.links_every_reader(resident) || selection::glass_availability(plan);
        self.config.screen_turn = self.links_every_reader(resident) || selection::screen_turn(plan);
        self.config.uikit.resource_usage =
            self.links_every_reader(resident) || selection::resource_usage(plan);
        if has_canvas || origin {
            if let Some((_, message)) = selection::unlinked_file_drops(plan) {
                return Err(message.into());
            }
        }
        let app_host = !resident && !origin && !has_canvas;
        reject_if!(!app_host && !(origin && self.packages.collection_providers(plan)) && self.uses_local_provider(plan) =>
            "Local Swift providers require a standalone UIKit app".into());
        let standalone = !resident && uikit;
        self.config.list_strip = exact_core_plan::lists::uses_strip(plan);
        self.config.list_marks = exact_core_plan::lists::uses_marks(plan);
        if !app_host {
            list_placement::check_unlinked(plan)?;
        } else {
            reject_if!(self.config.list_strip && (!standalone || matches!(self.own, Some(Own::Seed | Own::DynamicCore))) =>
                exact_apple_stamp::classify::STRIP_REMEDY.into());
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_list_pins(plan) {
            reject_if!(!(standalone || origin) || matches!(self.own, Some(Own::Seed | Own::DynamicCore)) => message.into());
            self.config.list_pins = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_list_selection(plan) {
            reject_if!(!(standalone || origin) || matches!(self.own, Some(Own::Seed | Own::DynamicCore)) => message.into());
            self.config.list_selection = true;
            self.config.list_primary = plan.has_list_primary();
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_geometry(plan) {
            reject_if!(!(standalone || origin) || matches!(self.own, Some(Own::Seed | Own::DynamicCore)) => message.into());
            self.config.geometry_observers = true;
        }
        if let Some((_, message)) = exact_apple_stamp::classify::unlinked_inspector_width(plan) {
            reject_if!(!standalone || matches!(self.own, Some(Own::Seed | Own::DynamicCore)) => message.into());
        }
        if let Some((_, message)) =
            choice.or_else(|| exact_apple_stamp::classify::unlinked_sidebar(plan))
        {
            reject_if!(!standalone => message.into());
        }
        self.select_app_providers(plan, manifest, standalone)?;
        if origin {
            // The collection's archive carries what the app selects, as `leave_core` says.
            self.own = None;
        }
        Ok(())
    }

    pub(super) fn separate_image_events(&self, origin: bool) -> bool {
        self.is_record() && !origin && !self.development && !self.config.uikit.delivery_check
    }

    pub(super) fn native_inputs(&self, native_hints: bool, worker: bool) -> bool {
        self.config.geometry_observers || (native_hints && !worker)
    }

    pub(super) fn link_intersections(&self, swift: &mut String, worker: bool) {
        if self.config.geometry_observers {
            swift.push_str(&format!(
                "let observerDisplayNoneMask: UInt32 = {}\n",
                exact_scene::state::DISPLAYNONE
            ));
            swift.push_str(include_str!("../../../scene/GeometryObservers.swift"));
            swift.push_str(include_str!("../../../swift/Intersections.swift"));
            swift.push_str(if worker {
                "func geometryCanDefer(_ scene: Snapshot) -> Bool { scene.authority != nil }\n"
            } else {
                "func geometryCanDefer(_ scene: Snapshot) -> Bool { false }\n"
            });
        }
    }

    pub(super) fn select_session_archive(
        &self,
        plan: Option<&exact_plan::Plan>,
        dedicated_base: bool,
        ibex_carrier: bool,
        development_app: Option<&Path>,
    ) -> (bool, Option<SessionArchive>) {
        let dedicated = self.is_some() || dedicated_base;
        let archive = plan.filter(|_| !dedicated).and_then(|plan| {
            SessionArchive::for_plan_with_code(
                plan,
                ibex_carrier,
                self.config.app_code,
                development_app,
            )
        });
        (dedicated, archive)
    }

    /// Auto-promotes an ordinary or core product to Tier-2 inline text (`LLP 1186.003` D1)
    /// without attaching the demo Stress Lab overlay.
    pub(super) fn promote_tier2(&mut self) -> bool {
        if matches!(self.own, None | Some(Own::Core)) {
            self.own = Some(Own::Tier2);
            return true;
        }
        false
    }

    /// Whether to link the interactive benchmark & Stress Lab overlay (`apps/tier2-text`).
    pub(super) fn has_tier2_stress_lab(&self) -> bool {
        self.is_tier2() && self.stress_lab
    }

    pub(super) fn set_tools(&mut self, tools: Option<widgets::tools::Tools>) {
        if tools.is_some() {
            self.own.get_or_insert(Own::Core);
            self.config.uikit.app_intents = true;
        }
        self.tools = tools;
    }

    /// Selects `exact_apple_world` on a core product when the app declares `worlds`.
    pub(super) fn set_worlds(&mut self, worlds: bool) {
        self.config.worlds = worlds;
        if worlds && self.own.is_none() {
            self.own = Some(Own::Core);
        }
    }

    /// Compiles the launch mark's report into the observed link and `GlyphTextView.swift`
    /// into a Tier-2 product, and into no other.
    pub(super) fn mark(&self, sources: &mut Vec<PathBuf>) {
        sources.swift(self.observed, "swift/LaunchMark");
        if self.is_tier2() {
            sources.push(root().join("apple/selection/GlyphLayout.swift"));
            sources.push(root().join("apple/selection/GlyphInks.swift"));
            sources.push(root().join("apple/swift/GlyphTextView.swift"));
            let holds = |file: &PathBuf| file.ends_with("selection/InlineControls.swift");
            let controls = sources.iter().any(holds);
            sources.swift(controls, "selection/GlyphControls");
            sources.swift(self.has_tier2_stress_lab(), "tests/swift/Tier2StressLab");
        }
    }

    /// Extra Apple frameworks and link-time invariants required by an opt-in product
    /// (`CoreText` for Tier-2 text; `_exact_snapshot_admits_canvas` for Canvas/World).
    pub(super) fn link_frameworks(&self, canvas: bool, has_engine: bool, args: &mut Vec<String>) {
        if self.is_tier2() {
            args.extend(swift_args("-framework", TEXT));
        }
        if has_engine && (canvas || self.config.worlds) {
            args.extend(swift_args(
                "-Xlinker",
                ["-u", "_exact_snapshot_admits_canvas"],
            ));
        }
    }

    pub(super) fn apply_plist(&self, opts: &mut exact_apple_stamp::plist::PlistOptions) {
        self.packages.apply_plist(opts);
        if self.config.playback.background || self.config.playback.picture {
            opts.add_background_modes(["audio".into()]);
        }
    }

    /// The property list, which names an observed link's product to the mark it reports: a
    /// signed bundle keeps that name under any identifier.
    pub(super) fn named(&self, plist: String) -> String {
        match self.own.filter(|_| self.observed) {
            Some(own) => plist.replace(
                "</dict></plist>",
                &format!(
                    "<key>ExactObserved</key><string>{}</string></dict></plist>",
                    &own.suffix(false)[1..]
                ),
            ),
            None => plist,
        }
    }

    /// Whether the product links a session archive of its own, outside the catalogue.
    pub(super) fn is_some(&self) -> bool {
        self.own.is_some()
    }

    pub(super) fn is_dynamic_core(&self) -> bool {
        self.own == Some(Own::DynamicCore)
    }

    pub(super) fn vector_data(
        &self,
        plan: &exact_plan::Plan,
        resident: bool,
        canvas: bool,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        use exact_apple_stamp::vectors;
        (!canvas && (resident || self.is_dynamic_core() || vectors::needed(plan)))
            .then(|| vectors::bake(plan))
            .transpose()
    }

    pub(super) fn simulator_checks(&self, options: Options) -> bool {
        options.simulator && !self.module_host && !self.phone
    }

    pub(super) fn is_shared_host(&self) -> bool {
        self.module_host || self.is_dynamic_core()
    }

    /// Whether the host opens app plans that its link never saw. Its placeholder's plan
    /// cannot select readers, so it links every one (LLP 1242 D4).
    pub(super) fn links_every_reader(&self, resident: bool) -> bool {
        resident || self.is_dynamic_core()
    }

    fn fixed_text_root(&self, plan: &exact_plan::Plan) -> bool {
        !self.development
            && !self.observed
            && !self.background_tasks
            && !self.packages.selected()
            // The text session has no part of any feature that the app or its host selects.
            && self.config == CoreArchivePlan::default()
            && CoreArchivePlan::fixed_text_root(plan)
    }

    pub(super) fn base_session(&mut self, plan: &exact_plan::Plan) -> &'static str {
        self.text_root = self.fixed_text_root(plan);
        if self.text_root || self.is_record() {
            "session"
        } else {
            // Transport exports the general session. Without a request entry
            // the linker strips the carrier.
            "transport"
        }
    }

    pub(super) fn select_plan_updates(
        &mut self,
        updates: bool,
        ibc: Option<&[u8]>,
        registry: &mut String,
    ) {
        if let Some(links) = &mut self.links {
            select_code(links, updates, ibc);
            if links.starts_with(exact_plan::code_links::header(true)) {
                self.config.uikit.bundled_plan = true;
                registry.push('\n');
                registry.push_str(BUNDLED_PLAN);
            }
        }
    }

    pub(super) fn select_haptic_commands(
        &mut self,
        plan: &exact_plan::Plan,
        hooks: &swift_hooks::SwiftHooks,
    ) -> bool {
        let needed = exact_core_plan::haptic_commands_required(plan)
            || self.is_dynamic_core()
            || hooks.resident
            || hooks.delivery != swift_hooks::DeliveryHooks::None;
        self.config.worker_haptics = hooks.worker_engine && needed;
        needed
    }

    /// What names the product apart from the default one; nothing for the default.
    pub(super) fn suffix(&self) -> &'static str {
        if self.phone {
            return "-dev-phone";
        }
        self.own.map_or("", |own| own.suffix(self.observed))
    }

    /// For a product on the core, the links generated for its plan and its registry in
    /// place of the current engine's: no link registry, since the links are compiled into
    /// the engine, and no routed entries. In the registry's place the host passes null for
    /// a session that opens its root at creation, and a word the session never reads for
    /// one whose first open is the host's. A plan the core does not admit whole is
    /// refused by the keys it lacks. Any other product keeps what it has.
    pub(super) fn register(
        &mut self,
        plan: &exact_plan::Plan,
        map: Option<&contract::SourceMap>,
        router: bool,
        images: bool,
        native_hints: bool,
        scene_admission: bool,
        header: &mut String,
        registry: &mut String,
    ) -> Result<()> {
        // The no_std engine omits the hit test that routes a captured down.
        self.config.host_requires_std = plan.captures_down();
        self.config.switch_control = exact_core_plan::needs_switch(plan);
        self.config.kept_mutations = plan.has_kept_mutations();
        self.config.system_spacing = exact_core_plan::needs_system_spacing(plan);
        let kept_protection = if self.config.kept_mutations {
            include_str!("../../../transport/KeptProtection.swift")
        } else {
            ""
        };
        self.config.lossless_changes = exact_core_plan::lossless_changes(plan);
        self.config.shared_streams = exact_core_plan::shares_streams(plan);
        self.config.frame_counts = exact_core_plan::host_facts::reads_frames(plan);
        self.config.uikit.scroll_drag_end = crate::selection::scroll_drag_end(plan);
        self.config.snap_changes = exact_core_plan::snap_changes(plan);
        self.config.swipe_toggles = exact_core_plan::presentation::has_swipe_toggles(plan);
        self.config.uikit.grouped_rows = exact_core_plan::presentation::has_grouped_rows(plan);
        self.config.uikit.grouped_labels = crate::selection::grouped_labels(plan);
        self.config.uikit.tile_reorder = exact_core_plan::lists::uses_tile_reorder(plan);
        self.config.uikit.section_reorder = exact_core_plan::lists::uses_section_reorder(plan);
        self.config.uikit.section_rows = exact_core_plan::lists::windows_sections(plan);
        if !self.text_root && !self.is_core() && !self.is_dynamic_core() {
            header.push_str(&self.text_header());
            registry.push_str(kept_protection);
            return Ok(());
        }
        self.config.images = images;
        let image_shims = if images { CORE_IMAGE_SHIMS } else { "" };
        // The shared text session holds the links of a fixed text.
        if self.embedded || (matches!(self.own, Some(Own::Core | Own::Tier2)) && !self.text_root) {
            self.config.markdown_runs = crate::selection::markdown_labels(plan);
            self.config.control_label = crate::selection::control_label(plan);
            self.config.select_control = exact_core_link::plan_uses_select(plan);
            self.config.search_tokens = exact_core_plan::search_tokens(plan);
            self.config.live_options = exact_core_plan::select_mounts(plan).next().is_some();
            self.config.uikit.split_detail_bar = selection::split_detail_bar(plan);
            self.config.uikit.key_routes = crate::selection::window_keys(plan);
            self.config.uikit.pointer_events = exact_core_plan::pointer_events(plan);
            self.config.uikit.pointer_samples = plan.names_samples();
            self.config.uikit.touch_facts = plan.reads_touch_facts();
            self.config.uikit.context_events = crate::selection::context_events(plan);
            self.config.bundle_version = exact_core_plan::host_facts::reads_bundle_version(plan);
            self.config.localized = exact_origin_state::time::reads_region(plan);
            self.config.wall_clock = crate::selection::reads_wall_clock(plan);
            self.config.uikit.page = exact_core_plan::host_facts::reads_window_visibility(plan);
            self.config.uikit.activities = exact_core_plan::uses_activities(plan);
            self.config.forget = exact_core_plan::calls_command(plan, exact_plan::FORGET);
            self.config.root_settings = plan.root_settings_required();
            self.config.shared_settings =
                self.config.root_settings && publication::supports_multiple_scenes(plan);
            // Use the large-table validation threshold as a proxy for launch work (LLP 1277 D8).
            self.config.uikit.large_binding_table = plan.bindings.len() >= 65_536;
            self.config.uikit.later_rows = exact_core_plan::lists::opens_long_pages(plan);
            if self.embedded {
                // The host supplies its own session. Its images live in the primary scene.
                *registry += image_shims;
                registry.push_str(kept_protection);
                return Ok(());
            }
            let mut gaps = exact_core_link::ProductGaps::default();
            self.config.development = self.development;
            let links = self.config.emit_links(
                plan,
                self.is_tier2(),
                native_hints.then_some(scene_admission),
                &mut gaps,
            );
            self.links = Some(links.map_err(|reason| {
                let failure = map.and_then(|map| crate::admit::paint_failure(plan, map, &gaps));
                let message =
                    format!("the incremental core does not admit this plan whole: {reason}");
                failure.unwrap_or_else(|| Failure::finding(message, &build_fix("device")))
            })?);
            if !self.development && !self.config.worlds {
                let any = self.config.any_expression;
                self.delivery = Some(delivery::LinkedValues::collect(plan, images, any)?);
            }
        }
        *header = self.text_header();
        let entries = if router {
            ""
        } else {
            "extension SessionView { func presentEntries() throws {} }\n"
        };
        *registry = format!("import UIKit\n{OPENS}\n{entries}{image_shims}{kept_protection}");
        // A fixed label has no commands, callbacks or changing links.
        if self.text_root {
            registry.push_str(
                r"struct FixedTextPublication {
  var sequence: UInt64 { get { 0 } set {} }
  var unapplied: Bool { get { false } set {} }
  var failure: String? { get { nil } set {} }
}
func initialPublication(_: SessionView.Type) -> FixedTextPublication { .init() }
@inline(__always) func fixedTextRoot(_: SessionView) -> Bool { true }
",
            );
        }
        Ok(())
    }

    /// The C of the inline text and of the renderer that draws it.
    fn text_header(&self) -> String {
        let (lab, uniform) = (self.has_tier2_stress_lab(), self.config.uniform);
        selected([
            (self.is_tier2(), swift_hooks::TIER2_TEXT_C_HEADER),
            (uniform, "#include \"Uniform.h\"\n"),
            (lab, swift_hooks::TIER2_STRESS_LAB_C_HEADER),
        ])
        .collect()
    }

    pub(super) fn emit_wall_clock(
        &self,
        (archive, canvas): (Option<SessionArchive>, Option<canvas::Configuration>),
        worker: bool,
        header: &mut String,
        registry: &mut String,
    ) {
        if self.config.wall_clock
            || self.is_dynamic_core()
            || archive.is_some_and(|a| a.wall_clock)
            || canvas.is_some_and(|c| c.wall_clock)
        {
            link_wall_clock(header, registry, worker, false);
            let localized = self.config.localized
                || self.is_dynamic_core()
                || archive.is_some_and(|a| a.localized)
                || canvas.is_some_and(|c| c.localized);
            wall_clock::ios(registry, localized);
        }
    }

    /// Wire `exact_images_sizes` for a core product with images to the session or captured
    /// archive's real `image_sizes` entry instead of a no-op stub (`LLP 1224.000` D2).
    pub(super) fn emit_image_sizes(
        &self,
        selected_inputs: Option<captured_inputs::CapturedInputs>,
        worker_engine: bool,
        header: &mut String,
        registry: &mut String,
    ) {
        return_if!(!self.config.images);
        let prefix = CapturedInputs::session_prefix(selected_inputs, worker_engine);
        let symbol = format!("{prefix}image_sizes");
        *header += &format!(
            "bool {symbol}(void *, const ExactSceneNaturalImageSize *, size_t, const uint8_t *, size_t);\n"
        );
        *registry += &format!("let exact_images_sizes = {symbol}\n");
    }

    pub(super) fn ios_plan(
        &self,
        development: bool,
        (catalogue, target, piece): (&str, &str, &str),
        host_requires_std: bool,
    ) -> CoreArchivePlan {
        CoreArchivePlan {
            target: target.into(),
            development,
            quick: development && target.ends_with("-sim"),
            catalogue: catalogue.into(),
            piece: piece.into(),
            tier2: self.is_tier2(),
            tier2_stress_lab: self.has_tier2_stress_lab(),
            text_root: self.text_root,
            host_requires_std: host_requires_std || self.config.host_requires_std,
            app_modules: self.packages.calls || self.config.uikit.push_wakes,
            app_module_views: self.packages.local_views(),
            bundle_version: self.config.bundle_version || self.config.uikit.delivery_check,
            ..self.config.clone()
        }
    }

    /// The uniform renderer's object, for an app that chooses it.
    pub(super) fn uniform_archive(
        &self,
        out: &Path,
        options: Options,
        (catalogue, target, piece): (&str, Option<&str>, &str),
        (resident, canvas): (
            Option<&prebuilt::Recipe>,
            Option<&super::canvas::CanvasProduct>,
        ),
        origin: Option<(&origin::Origin, &swift_hooks::SwiftHooks)>,
        minimum_os: &str,
    ) -> Result<Option<PathBuf>> {
        let Some(target) = target.filter(|_| self.config.uniform) else {
            return Ok(None);
        };
        let recipe = if let Some(canvas) = canvas {
            vec![canvas.rust_flags.clone()]
        } else if let Some(resident) = resident {
            // Its Swift reads the archive's copy of the scene that has pictures.
            let pictures = "'exact_canvas_images'".to_owned();
            vec![resident.rust_flags(options.development, None), pictures]
        } else if let Some(origin) = origin {
            let target = (target, options.development);
            origin_product::product_recipe(out, target, (catalogue, piece), origin)?
        } else {
            let plan = self.ios_plan(options.development, (catalogue, target, piece), false);
            core_archive_recipe("out", &plan, Some("links.rs"))?
        };
        let release = !options.development;
        super::uniform_archive(target, &recipe, minimum_os, release, out).map(Some)
    }

    /// The archive the product links: its own session archive, built in its directory, or
    /// for every other product the catalogue's `piece` under `prebuilt`.
    pub(super) fn archive(
        &self,
        out: &Path,
        options: Options,
        prebuilt: &Path,
        (catalogue, target, piece): (&str, &str, &str),
        host_requires_std: bool,
    ) -> Result<PathBuf> {
        match self.own {
            Some(Own::DynamicCore) => dynamic_archive(out, options, (catalogue, piece), self),
            Some(_) => {
                let plan = self.ios_plan(
                    options.development,
                    (catalogue, target, piece),
                    host_requires_std,
                );
                let archive = build_target_core_archive(out, &plan, self.links.as_deref())?;
                #[cfg(unix)]
                if self.delivery.is_some() {
                    let deps = fs::read_to_string(archive.with_extension("d"))?;
                    let source = out.join("core-links.rs");
                    reject_if!(!catalogue::dependencies(&deps)?.any(|p| p == source)
                        || fs::read_to_string(source).ok() != self.links =>
                        "The archive did not compile the selected evaluator and styles. Rebuild without Cargo overrides.".into());
                }
                Ok(archive)
            }
            None => Ok(prebuilt.join(format!(
                "{catalogue}/{target}/release/libexact_apple_{piece}.a"
            ))),
        }
    }
}

/// What a core product's host passes where another product passes its link registry.
const OPENS: &str = "func appLinks(_ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { openAtCreation ? nil : UnsafeMutableRawPointer(bitPattern: 1) }";

/// Core products with images publish `ImageSource` and `ImageStyle` directly through the
/// primary scene tables, so `ImageHost.swift` reads sources from `exact_snapshot_side_text`
/// without linking the companion image archive.
pub(super) const CORE_IMAGE_SHIMS: &str = "\
func exact_images_snapshot_source(_ raw: UnsafeRawPointer?, _ id: UInt32, _ count: UnsafeMutablePointer<Int>?) -> UnsafePointer<UInt8>? {
  exact_snapshot_side_text(raw, SceneTable.imagesource.rawValue, UInt64(id), count)
}
";

/// A host that accepts replacement bytecode needs the full native prelude.
pub fn select_code(links: &mut String, updates: bool, ibc: Option<&[u8]>) {
    if updates {
        exact_core_link::enable_plan_updates(links);
    } else if let Some(ibc) = ibc {
        links.push_str(&exact_js_ibex::links::for_module(ibc));
    }
}

/// Bind the wall clock refresh entry to the object that owns this session's engine.
pub fn link_wall_clock(header: &mut String, swift: &mut String, worker: bool, origin: bool) {
    let owner = match (origin, worker) {
        (true, _) => "origin_view",
        (_, true) => "worker",
        _ => "session",
    };
    let entry = format!("exact_{owner}_refresh_wall_clock");
    *header += &format!("bool {entry}(void *);\n");
    *swift += &format!(
        "func refreshSessionWallClock(_ session: UnsafeMutableRawPointer, _: Bool) -> Int32 {{ {entry}(session) ? 1 : -1 }}\n"
    );
}

#[cfg(test)]
#[path = "core_product_tests.rs"]
mod tests;
#[cfg(all(test, target_os = "macos"))]
pub(super) use tests::recipes::dynamic_recipe_compiles_the_engine_on_the_host;
#[cfg(test)]
pub(super) use tests::{command, registered_product};

#[cfg(test)]
#[path = "menu_hooks_tests.rs"]
mod menu_hooks_tests;

#[cfg(test)]
#[path = "orientationlock_tests.rs"]
mod orientationlock_tests;

#[cfg(test)]
#[path = "audio_tests.rs"]
mod audio_tests;

#[cfg(test)]
#[path = "beside_drawing_tests.rs"]
mod beside_drawing_tests;

#[cfg(test)]
#[path = "hatches_tests.rs"]
mod hatches_tests;
