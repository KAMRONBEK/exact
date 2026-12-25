//! Which hooks a plan, its options and a fixture app select.
use super::super::{core_product, Options, SwiftFiles};
use super::{fades_disabled, swift, window_hooks, SwiftHooks};
use crate::selection;
use exact_schema::PropId;

impl SwiftHooks {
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
        self.back_history = navigation
            && (reloadable || selection::native_property(plan, &[PropId::NavigationKey]));
        let material_container =
            self.material && (reloadable || selection::material_container(plan));
        self.moving_mounts = reloadable
            || navigation
            || selection::moving_mounts(plan)
            || material_container && self.row_recycle;
        self.ordered_materials = material_container && self.moving_mounts;
        self.recycled_glass_groups = self.ordered_materials
            && self.row_recycle
            && (reloadable || selection::native_property(plan, &[PropId::GlassGroup]));
        self.alert_default = reloadable || selection::alert_default(plan);
        self.menu_commands = reloadable || selection::menu_commands(plan);
        self.shortcuts = self.menu_commands || selection::shortcuts(plan);
        self.button_hints = reloadable || selection::control_hints(plan);
        self.search_field = self.field && (reloadable || selection::search_field(plan));
        self.in_app_abi = in_app_abi;
        self.in_app_styled = styled;
        self.route_split = !plan.route_splits.is_empty();
        self.modal_sheets = navigation && reloadable || sheets;
        self.route_splits = window_hooks::route_split_specs(plan);
        self.route_detents = window_hooks::route_detent_specs(plan);
        self.sheet_options = window_hooks::sheet_options(plan);
        self.route_grabber = self.live_routes()
            || sheets
                && plan.nodes.iter().any(|node| {
                    selection::has_prop(plan, &node, PropId::NavigationGrabber)
                        && selection::has_prop(plan, &node, PropId::NavigationKey)
                });
        self.selected_stop = self.live_routes()
            || navigation && selection::native_property(plan, &[PropId::NavigationSelectedDetent]);
        self.route_sheet_sizes = plan.sheet_sizes().collect();
        self.window_split_acceptance = navigation && development && self.route_split;
        self.menu_interactions |= dynamic_core;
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

    pub(in super::super) fn select_menus(
        &mut self,
        out: &mut String,
        sources: &mut Vec<std::path::PathBuf>,
        chrome: bool,
        menus: bool,
        contexts: bool,
    ) {
        self.menu_interactions |= menus && contexts;
        if chrome && menus {
            sources.group("swift", &["BarMenu", "BarSelection"]);
        }
        sources.swift(menus, "swift/ButtonMenu");
        sources.swift(menus && contexts, "swift/LinkMenu");
        swift_sources! { out;
            chrome && menus => ["@MainActor @inline(__always) func settleBarSelection(_ host: SessionView, _ accepted: Bool) {\n  BarPop.settle(host, accepted)\n  refreshBarMenus(host)\n}\n"];
            chrome && !menus => ["@MainActor @inline(__always) func barMenu(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) -> UIMenu? { nil }\n"];
            menus => ["@MainActor @inline(__always) func menuHitHook(_ view: UIView, _ hit: UIView?) -> UIView? { menuHit(view, hit) }\n"];
            menus && self.scroll_touch => ["extension ControlMenuButton: SceneTapTarget {}\n"];
            menus && self.images => [include_str!("../../../swift/MenuSymbol.swift")];
            menus && !self.images => ["@MainActor func menuSymbol(_ host: SessionView, _ scene: Snapshot, _ id: UInt32, render: Bool) -> (key: String?, image: UIImage?) { (nil, nil) }\n"];
            !menus => ["@inline(__always) func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n@inline(__always) func refreshButtonMenus(_ host: SessionView) {}\n"];
            !(menus && contexts) => ["@inline(__always) func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n"];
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
        self.alerts = shared || selection::alerts(plan);
        self.accessibility =
            own.config.list_selection || shared || self.alerts || selection::accessibility(plan);
        self.test_identifiers = shared || selection::test_identifiers(plan);
        let appearance = shared || fades_disabled(plan);
        self.visual_effects = appearance || selection::visual_effects(plan);
        self.snap = shared || selection::snap(plan);
        // A reloadable host has no pills, so only the app's own faces link their field.
        self.field_atoms = own.config.inline_atoms && exact_core_plan::field_atoms(plan);
        self.document_head = shared || selection::native(plan, "Head");
        self.colour_scopes = shared || selection::colour_scopes(plan);
        self.hrefs = shared || selection::hrefs(plan);
        self.keyboard_geometry = shared || selection::keyboard_geometry(plan);
        self.field_keys = shared || selection::window_keys(plan);
        self.hover = shared || selection::listens(plan, exact_plan::EventKind::Hover);
        self.context_events = shared || selection::context_events(plan);
        self.group_opacity = appearance
            || selection::group_opacity(plan)
            || (self.alpha_shadow && selection::emits_paint(plan));
        self.spring_links = shared || selection::spring_links(plan);
        self.drag_links = shared || selection::drag_links(plan);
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
    ) -> bool {
        let Options {
            simulator,
            development,
            ..
        } = options;
        self.appearance_acceptance = (development || simulator) && app == "apple-appearance";
        let accessibility_fixture = matches!(
            app,
            "product-tabs" | "hidden-row-access" | "inline-access" | "tab-hints" | "editor-hints"
        );
        self.notes_acceptance = development && app == "notes" && !is_resident;
        self.captured_input_acceptance = simulator
            && matches!(
                app,
                "apple-list-captured-inputs" | "apple-image-captured-inputs"
            )
            && !is_resident;
        self.list_acceptance = (app == "apple-list-captured-inputs"
            || (development || simulator) && matches!(app, "apple-list" | "apple-list-loopback"))
            && !is_resident;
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
        self.alerts_acceptance = (development || simulator) && app == "apple-alerts";
        accessibility_fixture
    }
}
