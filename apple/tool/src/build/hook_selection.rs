//! Which hooks a plan, its options and a fixture app select.
use super::super::{core_archive::CoreArchivePlan, core_product, Options, SwiftFiles};
use super::{fades_disabled, swift, window_hooks, SwiftHooks};
use crate::{root, selection, Result};
use exact_schema::PropId;
use std::{
    fs,
    path::{Path, PathBuf},
};

impl SwiftHooks {
    pub(super) fn sidebar_lists(&self) -> bool {
        self.grouped_rows
            && (self.owner.inspector || self.owner.split_sidebar)
            && self.window_host
            && self.route_split
            && self.chrome_badges
    }

    pub(crate) fn select_list_paint(
        &mut self,
        plan: &exact_plan::Plan,
        dynamic: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        self.pinned_headers = self.appearance && (dynamic || selection::pinned_headers(plan));
        self.grouped_rows =
            self.appearance && (dynamic || exact_core_plan::presentation::has_grouped_rows(plan));
        sources.swift(self.pinned_headers, "list-placement/SectionPinning");
        sources.swift(self.pinned_headers, "swift/SectionHeaders");
        self.swipe_actions =
            self.snap && (dynamic || exact_core_plan::presentation::has_swipe_groups(plan));
        sources.swift(self.swipe_actions, "list-placement/SwipeRow");
        sources.swift(self.swipe_actions, "swift/SwipeActions");
        let rests = dynamic || exact_core_plan::presentation::has_swipe_toggles(plan);
        sources.swift(
            self.swipe_actions && self.row_recycle && rests,
            "swift/SwipeRest",
        );
        sources.swift(
            self.snap && self.row_recycle && self.appearance,
            "list-placement/PageReuse",
        );
        if self.grouped_rows {
            sources.push(crate::root().join("apple/swift/GroupedLines.swift"));
            sources.swift(true, "list-placement/GroupedTitle");
            sources.swift(
                dynamic || selection::readable_rows(plan),
                "list-placement/ReadableLines",
            );
            self.delete_rows =
                self.snap && (dynamic || exact_core_plan::presentation::has_grouped_delete(plan));
            sources.swift(self.delete_rows, "swift/DeleteDismissal");
            sources.swift(self.sidebar_lists(), "panes/SidebarSelection");
            sources.swift(self.sidebar_lists(), "panes/SidebarList");
            self.sidebar_counts = self.sidebar_lists()
                && (dynamic || exact_core_plan::presentation::has_grouped_counts(plan));
            sources.swift(self.sidebar_counts, "panes/SidebarCount");
        }
    }

    pub(in super::super) fn select_system_actions(
        &mut self,
        plan: &exact_plan::Plan,
        reloadable: bool,
    ) {
        self.accessibility_actions = reloadable || exact_core_plan::accessibility_actions(plan);
        self.page_turn = reloadable
            || exact_core_plan::has_accessibility_action(
                plan,
                exact_schema::AccessibilityAction::PageNext,
            );
    }

    pub(in super::super) fn configure_window_hosts(
        &mut self,
        plan: &exact_plan::Plan,
        navigation: bool,
        in_app_abi: bool,
        styled: bool,
        development: bool,
        dynamic_core: bool,
    ) {
        let reloadable = self.resident || dynamic_core;
        let sheets = navigation && selection::route_sheets(plan);
        self.window_host = navigation;
        self.state_only_scene = (self.local_collection && navigation)
            || (!navigation || self.account_view) && plan.has_restoration_state();
        self.handoff = plan.publishes_handoff();
        self.restoration_lookup = navigation
            && !self.account_view
            && !self.local_collection
            && exact_core_plan::native_tables::restoration_resources(plan)
                .next()
                .is_some();
        self.back_history = navigation
            && (reloadable || selection::native_property(plan, &[PropId::NavigationKey]));
        let material_container =
            self.material && (reloadable || selection::material_container(plan));
        self.route_zoom = navigation
            && (reloadable || selection::native_property(plan, &[PropId::NavigationSource]));
        self.shared_elements = navigation && (reloadable || exact_core_plan::shared_elements(plan));
        self.route_motion = navigation
            && super::super::prebuilt::route_motion(
                self.canvas,
                reloadable,
                exact_core_plan::page_motion::has_page_motion(plan),
            );
        self.moving_mounts = reloadable
            || navigation
            || selection::moving_mounts(plan)
            || material_container && self.row_recycle;
        self.ordered_materials = material_container && self.moving_mounts;
        self.recycled_glass_groups = self.ordered_materials
            && self.row_recycle
            && (reloadable || selection::native_property(plan, &[PropId::GlassGroup]));
        let (panels, menus) = selection::popover_toggles(plan);
        self.popover_toggle = reloadable || panels;
        self.menu_toggle = reloadable || menus;
        self.alert_default = reloadable || selection::alert_default(plan);
        self.shortcut_only = reloadable
            || exact_core_plan::native_tables::plan_uses_menu_placement(plan, "shortcut");
        self.menu_commands = reloadable || selection::menu_commands(plan);
        self.shortcuts = self.menu_commands || selection::shortcuts(plan);
        self.icon_rows = reloadable || selection::icon_rows(plan);
        self.find_button = reloadable || selection::find_button(plan);
        self.undo_button = reloadable || selection::undo_button(plan);
        self.pad_buttons = reloadable || selection::pad_buttons(plan);
        self.button_hints = reloadable || selection::control_hints(plan);
        self.access_options = reloadable || exact_core_plan::access_options(plan);
        self.list_rotors = reloadable || exact_core_plan::list_rotors(plan);
        self.combobox = reloadable || selection::combobox(plan);
        self.glass_unions = reloadable || exact_core_plan::glass_unions(plan);
        self.window_rotors = reloadable || exact_core_plan::window_rotors(plan);
        self.select_system_actions(plan, reloadable);
        self.access_focus = reloadable || selection::accessibility_focus(plan);
        self.access_disabled = reloadable || selection::access_disabled(plan);
        self.search_field = self.field && (reloadable || selection::search_field(plan));
        self.in_app_abi = in_app_abi;
        self.in_app_styled = styled;
        self.route_split = !plan.route_splits.is_empty();
        self.modal_sheets = navigation && reloadable || sheets;
        self.page_grounds = navigation && (reloadable || selection::page_fills(plan));
        self.inspector_widths = selection::inspector_widths(plan);
        self.route_splits = window_hooks::route_split_specs(plan);
        self.route_detents = window_hooks::route_detent_specs(plan);
        if sheets && !reloadable {
            self.page_detents = exact_core_plan::native_tables::page_stops(plan).collect();
        }
        self.sheet_placements = plan
            .route_sheet_placements
            .iter()
            .map(|row| (row.route.0 + 1, plan.str(row.placement).to_owned()))
            .collect();
        self.sheet_options = window_hooks::sheet_options(plan);
        self.route_grabber = self.live_routes()
            || sheets
                && plan.nodes.iter().any(|node| {
                    selection::has_prop(plan, &node, PropId::NavigationGrabber)
                        && selection::has_prop(plan, &node, PropId::NavigationKey)
                });
        self.report_stop = self.live_routes()
            || sheets && selection::listens(plan, exact_plan::EventKind::ExactDetentChange);
        self.selected_stop = self.live_routes()
            || navigation && selection::native_property(plan, &[PropId::NavigationSelectedDetent]);
        self.sheet_stops = self.live_routes()
            || sheets && exact_core_plan::native_tables::limits_sheet_stops(plan);
        self.route_sheet_sizes = plan.sheet_sizes().collect();
        self.window_split_acceptance = navigation
            && development
            && self.route_split
            && !self.account_view
            && !self.local_collection;
        self.menu_interactions |= dynamic_core;
    }

    // A template reads column frames from the engine. Its placeholder has no
    // split routes and must not select the per-app divider or pane controls.
    pub(crate) fn presents_splits(&self) -> bool {
        self.live_routes() || (self.window_host && self.route_split)
    }

    pub(crate) fn resizable_split(&self) -> bool {
        self.window_host && self.route_splits.iter().any(|s| s.3 > s.2)
    }

    pub(crate) fn hides_panes(&self) -> bool {
        self.window_host && self.route_split && self.pane_choice
    }

    pub(crate) fn attach_scene_fixture(
        &self,
        app: &str,
        simulator_checks: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        if simulator_checks
            && self.local_collection
            && self.account_windows
            && self.test_identifiers
        {
            let fixture = match app {
                "notebook-scenes" => "Scenes",
                "compiled-stream-scenes" | "module-stream-scenes" => "StreamScenes",
                _ => return,
            };
            sources.group("tool/tests/origin", &["SceneDriver", fixture]);
        }
    }

    pub(crate) fn attach_window_sources(&self, sources: &mut Vec<PathBuf>) {
        let root = crate::root();
        sources.swift(
            self.state_only_scene
                || (self.window_host && !self.account_view && !self.local_collection),
            "restoration/SceneRecord",
        );
        sources.swift(
            (self.local_collection || self.account_view) && self.state_only_scene,
            "restoration/OriginRecord",
        );
        sources.swift(
            self.canvas && self.state_only_scene,
            "restoration/CanvasLaunch",
        );
        if self.window_host {
            sources.group(
                "swift",
                &["Navigation", "BackStack", "ModalPresent", "PageOrigin"],
            );
            sources.swift(self.local_collection, "origin/OriginLinks");
            sources.swift(self.back_history, "swift/HistoryPop");
            sources.swift(
                !self.account_view && !self.local_collection,
                "swift/WindowHost",
            );
            sources.swift(
                self.local_collection && self.account_windows,
                "origin/OriginScenes",
            );
            if self.restoration_lookup {
                sources.group(
                    "restoration",
                    &["RestorationInterval", "RestoringWindowHost"],
                );
            }
            sources.swift(self.presents_splits(), "panes/SplitHost");
        }
        sources.swift(
            self.window_split_acceptance,
            "tests/swift/WindowSplitChecks",
        );
        if self.resident
            || self.navigation_acceptance
            || self.tabs_acceptance
            || self.notes_acceptance
        {
            sources.push(root.join("apple/development/Visibility.swift"));
        }
        if self.resident {
            sources.group(
                "development",
                &["Input", "Listener", "LiveReload", "LiveServer", "FrameSpan"],
            );
        }
        sources.swift(self.tabs_acceptance, "development/Input");
        if self.notes_acceptance {
            let patterns = root.join(window_hooks::BORDER_PATTERNS);
            if !sources.contains(&patterns) {
                sources.push(patterns);
            }
            sources.push(root.join("apple/development/Input.swift"));
            sources.group(
                "tests/swift",
                &[
                    "Notes",
                    "Comparison",
                    "Fixtures",
                    "Drawing",
                    "SceneChecks",
                    "Buttons",
                    "Fields",
                    "Timing",
                    "Back",
                    "WireNotes",
                ],
            );
        }
    }

    pub(in super::super) fn paint_layer(&self) -> &'static str {
        swift(self.group_opacity, "independentPaint(id)", "layers[id]")
    }

    pub(in super::super) fn live_routes(&self) -> bool {
        self.window_host && self.owner.reloadable
    }

    pub(in super::super) fn uses_menu_interactions(&self) -> bool {
        self.menu_interactions
            || self.native_views
            || self.app_modules
            || self.worlds
            || self.resident
    }

    pub(in super::super) fn select_plan_chrome(
        &mut self,
        out: &mut String,
        sources: &mut Vec<PathBuf>,
        plan: &exact_plan::Plan,
        config: &mut CoreArchivePlan,
        chrome: bool,
        reloadable: bool,
    ) {
        self.select_chrome_extras(chrome, plan, reloadable, sources);
        config.header_default = self.header_default;
        config.bar_priority = self.bar_priority;
        config.bar_groups = self.bar_groups;
        config.uikit.bar_customization =
            chrome && (reloadable || exact_core_plan::customizable_bar(plan));
        config.bar_placement = self.bar_placement;
        config.bar_axis = self.bar_axis;
        config.back_display = self.back_display;
        let menus = config.uikit.bar_menus && self.alerts;
        let contexts = self.hrefs
            && (reloadable || selection::native_property(plan, &[PropId::ContextPopover]))
            || self.native_tab_bar && selection::tab_menus(plan)
            || self.context_events && selection::context_menu_actions(plan);
        self.select_menus(out, sources, chrome, menus, contexts);
        if menus && self.images {
            out.push_str(super::super::images::menu_picture_swift(
                reloadable || selection::menu_pictures(plan),
            ));
        }
        self.list_menus =
            menus && contexts && (reloadable || exact_core_plan::lists::uses_menu(plan));
        if self.list_menus {
            sources.group("list-selection", &["ListMenu", "ListActionRows"]);
        }
        let previews = menus
            && contexts
            && self.hrefs
            && (reloadable || selection::native_property(plan, &[PropId::ContextPreview]));
        sources.swift(previews, "swift/LinkContentPreview");
        let rows = menus && contexts && (reloadable || selection::row_menus(plan));
        sources.swift(rows, "swift/RowPreview");
        swift_sources! { out;
            config.uikit.bar_customization => [include_str!("../../../bar-customization/Customization.swift")];
            self.accessibility_actions && chrome => [include_str!("../../../accessibility/BarActions.swift")];
            rows && !self.appearance => ["extension SessionView { func independentPaint(_ id: UInt32) -> CALayer? { nil } }\n"];
        }
    }

    pub(in super::super) fn select_menus(
        &mut self,
        out: &mut String,
        sources: &mut Vec<std::path::PathBuf>,
        chrome: bool,
        menus: bool,
        contexts: bool,
    ) {
        self.menu_interactions |= menus && contexts;
        self.button_menus |= menus;
        if chrome && menus {
            sources.group("swift", &["BarMenu", "BarSelection"]);
        }
        sources.swift(menus, "swift/ButtonMenu");
        sources.swift(menus && self.menu_toggle, "controls/MenuToggle");
        sources.swift(menus && contexts, "swift/LinkMenu");
        swift_sources! { out;
            chrome && menus => ["@MainActor @inline(__always) func settleBarSelection(_ host: SessionView, _ accepted: Bool) {\n  BarPop.settle(host, accepted)\n  refreshBarMenus(host)\n}\n"];
            chrome && !menus => ["@MainActor @inline(__always) func barMenu(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) -> UIMenu? { nil }\n@MainActor @inline(__always) func barMenuFlag(_ host: SessionView, _ id: UInt32) -> UInt32 { 0 }\n"];
            menus => ["@MainActor @inline(__always) func menuHitHook(_ view: UIView, _ hit: UIView?) -> UIView? { menuHit(view, hit) }\n"];
            menus && self.scroll_touch => ["extension ControlMenuButton: SceneTapTarget {}\n"];
            // `ButtonMenu.swift` names UIKit's button also where every button is a box.
            menus && !self.button => ["final class SceneButton: UIButton { weak var host: SessionView? }\n"];
            menus => [include_str!("../../../scene/MenuLabels.swift")];
            menus && self.images => [include_str!("../../../scene/MenuImage.swift"), include_str!("../../../swift/MenuSymbol.swift")];
            menus && !self.images => ["@inline(__always) func isImageSceneKind(_ kind: UInt32) -> Bool { false }\n@MainActor func menuSymbol(_ host: SessionView, _ scene: Snapshot, _ id: UInt32, render: Bool) -> (key: String?, image: UIImage?, alternative: String) { (nil, nil, \"\") }\n@inline(__always) func preferMenuImage(_ item: UIMenuElement) {}\n"];
            !menus => ["@inline(__always) func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n@inline(__always) func refreshButtonMenus(_ host: SessionView) {}\n"];
            menus && contexts && !self.hrefs => ["extension Snapshot { @inline(__always) func hrefValue(_ id: UInt32) -> String { \"\" } }\n"];
            !(menus && contexts) => ["@inline(__always) func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n"];
        }
    }

    /// Link the checks that a simulator test of text reads in its own fixture app.
    /// Adds what VoiceOver reads and does in the app.
    pub(in super::super) fn attach_accessibility(
        &self,
        out: &Path,
        plan: &exact_plan::Plan,
        (images, reloadable): (bool, bool),
        sources: &mut Vec<PathBuf>,
    ) -> Result<()> {
        if !self.accessibility {
            return Ok(());
        }
        let accessibility = swift(
            images,
            exact_scene_images::ACCESSIBILITY_SWIFT,
            exact_scene::ACCESSIBILITY_SWIFT,
        );
        let file = out.join("SceneAccessibility.swift");
        fs::write(&file, accessibility)?;
        sources.push(file);
        sources.push(root().join("apple/accessibility/Accessibility.swift"));
        let default_focus = reloadable || exact_core_plan::default_focus(plan);
        sources.swift(default_focus, "accessibility/DefaultFocus");
        let focus = reloadable || selection::accessibility_focus(plan);
        sources.swift(focus, "accessibility/AccessFocus");
        sources.group("", &selection::element_access(plan, reloadable));
        if self.accessibility_acceptance {
            sources.swift(true, "accessibility/FlatAccessibility");
            sources.group(
                "tool/tests/accessibility",
                &["Checks", "Reading", "Reference", "RotorChecks", "Tree"],
            );
        }
        Ok(())
    }

    pub(in super::super) fn select_text_checks(
        &mut self,
        app: &str,
        config: &CoreArchivePlan,
        pads_runs: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        self.atom_checks = app == "inline-atoms" && config.inline_atoms;
        self.field_atom_checks = app == "field-atoms" && self.field_atoms;
        self.atom_press_checks = app == "press-atoms" && config.atom_press;
        self.run_checks = app == "inline-runs" && pads_runs;
        self.tip_checks = app == "pointer-tips" && self.pointer_titles;
        self.fit_checks = app == "fitting-text";
        self.leaving_checks = matches!(app, "leaving-field" | "inline-keyboard");
        self.language_checks = app == "languages" && config.text_language;
        self.selected_run_checks = app == "selected-runs";
        self.measured_checks = app == "measured" && config.range_frames;
        self.find_checks = app == "textarea-find" && config.editor_find;
        self.format_checks = app == "formats" && self.field;
        for (linked, file) in [
            (self.atom_checks, "AtomChecks"),
            (self.field_atom_checks, "FieldAtomChecks"),
            (self.atom_press_checks, "AtomPressChecks"),
            (self.run_checks, "RunChecks"),
            (self.tip_checks, "TipChecks"),
            (self.fit_checks, "FitChecks"),
            (self.leaving_checks, "LeavingChecks"),
            (self.language_checks, "LanguageChecks"),
            (self.selected_run_checks, "SelectedRunChecks"),
            (self.measured_checks, "MeasuredChecks"),
            (self.find_checks, "FindChecks"),
            (self.format_checks, "FormatProbe"),
            (self.format_checks, "FormatChecks"),
        ] {
            sources.swift(linked, &format!("tool/tests/fields/{file}"));
        }
    }

    pub(super) fn universal_readers(&self) -> bool {
        self.resident || self.development || self.owner.reloadable
    }

    pub(in super::super) fn select_plan_readers(
        &mut self,
        plan: &exact_plan::Plan,
        own: &core_product::Selected,
        simulator_checks: bool,
    ) {
        let shared = own.links_every_reader(self.resident);
        self.native_measure = own.config.native_measure;
        self.pointer_titles = shared || selection::pointer_titles(plan);
        self.alerts = shared || selection::alerts(plan);
        self.accessibility = own.config.list_selection
            || shared
            || self.alerts
            || selection::accessibility(plan)
            || own.config.atom_press;
        self.test_identifiers = shared || selection::test_identifiers(plan);
        let appearance = shared || fades_disabled(plan);
        self.visual_effects = appearance || selection::visual_effects(plan);
        self.snap = shared || selection::snap(plan);
        self.scrolls_left = shared || exact_core_plan::lists::scrolls_left(plan);
        self.later_rows = !self.development && exact_core_plan::lists::opens_long_pages(plan);
        // A reloadable host has no pills, so only the app's own faces link their field.
        self.field_atoms = own.config.inline_atoms && exact_core_plan::field_atoms(plan);
        self.field_presses = self.field_atoms && own.config.atom_press;
        self.document_head = shared || selection::native(plan, "Head");
        self.colour_scopes = shared || selection::colour_scopes(plan);
        self.hrefs = shared || selection::hrefs(plan);
        self.keyboard_geometry = shared || selection::keyboard_geometry(plan);
        self.field_keys = shared || selection::window_keys(plan);
        self.key_releases = shared || selection::listens(plan, exact_plan::EventKind::Keyup);
        self.hover = shared
            || exact_core_plan::hover_looks(plan)
            || selection::listens(plan, exact_plan::EventKind::Hover);
        self.hover_pointer = shared || super::super::hover_look::pointer(plan);
        self.pointer_events = shared || exact_core_plan::pointer_events(plan);
        self.down_capture = shared || plan.captures_down();
        self.pointer_samples = shared || plan.names_samples();
        self.touch_facts = shared || plan.reads_touch_facts();
        self.context_events = shared || selection::context_events(plan);
        self.group_opacity = appearance
            || own.config.box_edges
            || selection::group_opacity(plan)
            || (self.alpha_shadow && selection::emits_paint(plan));
        self.spring_links = shared || selection::spring_links(plan);
        self.drag_files = shared || selection::drag_files(plan);
        self.drag_links = shared || selection::drag_links(plan);
        self.link_moves = shared || selection::link_moves(plan);
        self.drag_results = shared || selection::drag_results(plan);
        self.local_drops = shared || selection::local_drops(plan);
        self.image_accessibility_acceptance =
            simulator_checks && self.images && self.accessibility && !self.canvas;
    }

    /// Link the checks that a fixture app names. Answer whether it checks accessibility.
    pub(in super::super) fn select_fixtures(
        &mut self,
        app: &str,
        options: Options,
        is_resident: bool,
        sources: &mut Vec<PathBuf>,
    ) -> bool {
        let Options {
            simulator,
            development,
            ..
        } = options;
        self.appearance_acceptance = (development || simulator) && app == "apple-appearance";
        if self.appearance_acceptance {
            sources.group("tool/tests/appearance", &["Checks", "WindowPaint"]);
        }
        sources.swift(
            development && app == "list-menu",
            "tool/tests/gestures/list-menu/ListActions",
        );
        sources.swift(
            simulator && development && app == "keyboard-focus",
            "tool/tests/accessibility/KeyboardFocus",
        );
        sources.swift(
            simulator && matches!(app, "combobox-palette" | "combobox-probe"),
            "tool/tests/accessibility/ComboWitness",
        );
        let accessibility_fixture = matches!(
            app,
            "product-tabs"
                | "hidden-row-access"
                | "inline-access"
                | "tab-hints"
                | "editor-hints"
                | "disclosure-access"
                | "sidebar-disclosure"
                | "keyboard-focus"
                | "collection-items"
                | "radio-size"
                | "system-actions"
                | "list-menu"
                | "scroll-status"
                | "page-turn"
                | "page-turn-manual"
                | "page-turn-delay"
                | "page-turn-routes"
                | "a-rotor"
                | "a-rotor-pages"
                | "a-rotor-window"
                | "a-rotor-quiet"
                | "input-labels"
                | "access-focus"
                | "button-value"
                | "activation-point"
        );
        // The shared accessibility checks exercise segmented controls even in a
        // keyboard fixture whose own controls are all buttons.
        if development && accessibility_fixture && !self.radio_segments {
            self.radio_segments = true;
            sources.swift(true, "controls/RadioSegments");
        }
        self.notes_acceptance = development && app == "notes" && !is_resident;
        self.captured_input_acceptance = simulator
            && matches!(
                app,
                "apple-list-captured-inputs" | "apple-image-captured-inputs"
            )
            && !is_resident;
        sources.swift(
            self.captured_input_acceptance,
            "tool/tests/list/CapturedChecks",
        );
        self.list_acceptance = (app == "apple-list-captured-inputs"
            || (development || simulator) && matches!(app, "apple-list" | "apple-list-loopback"))
            && !is_resident;
        sources.swift(self.list_acceptance, "tool/tests/list/ListChecks");
        self.navigation_acceptance = simulator
            && (matches!(app, "apple-navigation" | "navigation-inset-work")
                || app.starts_with("navigation-late-scroll-"));
        self.scene_admission_acceptance = simulator && app == "scene-admission";
        self.nested_paging_fixture = simulator
            && matches!(
                app,
                "nested-paging" | "nested-paging-direct" | "nested-paging-placements"
            );
        self.nav_pop_acceptance =
            simulator && (app == "phase-urls" || app.starts_with("phase-urls-"));
        self.native_callback_acceptance =
            simulator && (app == "native-callbacks" || app.starts_with("native-callbacks-"));
        self.tabs_acceptance = development && app == "apple-tabs";
        sources.swift(self.tabs_acceptance, "tool/tests/navigation/Tabs");
        if self.navigation_acceptance {
            sources.group(
                "tool/tests/navigation",
                &[
                    "Checks",
                    "HeaderChecks",
                    "LateScroll",
                    "ModalRaceSupport",
                    "NativeCard",
                ],
            );
            sources.swift(development, "tool/tests/navigation/SheetPicker");
        }
        self.alerts_acceptance = (development || simulator) && app == "apple-alerts";
        sources.swift(self.alerts_acceptance, "tool/tests/alerts/Checks");
        self.fields_acceptance =
            development && matches!(app, "apple-fields" | "phase-field-composition");
        self.image_acceptance =
            self.images && development && matches!(app, "apple-images" | "apple-image-mount");
        sources.swift(self.image_acceptance, "tool/tests/images/ProductChecks");
        sources.swift(
            self.image_accessibility_acceptance,
            "tool/tests/images/MixedChecks",
        );
        accessibility_fixture
    }
}
