//! Which readings and writers of a window's owner a plan needs.

use super::route_detent_specs;
use crate::selection;
use exact_core_plan::BindingKey;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OwnerPolicy {
    pub arrangement: bool,
    pub route_bar: bool,
    pub edge_bar: bool,
    pub enabled: bool,
    pub keep_height: bool,
    pub owner_keyboard: bool,
    pub keyboard_guide: bool,
    pub keyboard_tracking: bool,
    pub chain: bool,
    pub insets: selection::inset_readers::InsetReaders,
    pub reloadable: bool,
    pub vertical_bar: bool,
    pub sidebar: bool,
    pub bar_width: bool,
    pub bar_guide: bool,
    pub view_geometry: bool,
    pub size_classes: bool,
    pub accessory_environment: bool,
    pub document_regions: bool,
    pub inspector: bool,
    pub split_sidebar: bool,
    pub split_detail_bar: bool,
    pub search_detail: bool,
    pub search_controls: bool,
    pub search_tokens: bool,
    pub reorder_credit: bool,
    pub section_reorder: bool,
    pub element_scroll: bool,
    pub resize_end: bool,
    pub smooth_end: bool,
    pub smooth_row: bool,
    pub scroll_policy: bool,
    pub scroll_content_inset: bool,
    pub view_margins: bool,
    pub controller_margins: bool,
    pub scroll_phase: bool,
    pub scroll_geometry: bool,
    pub scroll_indicators: bool,
    pub scroll_drag_start: bool,
    pub scroll_drag_end: bool,
    pub snap_changes: bool,
    pub scroll_status: bool,
    pub status_bar_ports: bool,
    pub sibling_scrolls: bool,
    pub scroll_changes: bool,
    pub list_strip: bool,
    pub scroll_completion: bool,
}

impl OwnerPolicy {
    pub(crate) fn select_geometry(
        &mut self,
        plan: &exact_plan::Plan,
        resident: bool,
        dynamic_core: bool,
        canvas: bool,
    ) -> bool {
        let reloadable = resident || dynamic_core;
        self.document_regions |= reloadable;
        // The starter plan has no readers. A later plan can measure a view or scroll port.
        self.scroll_geometry |= reloadable && !canvas;
        self.scroll_phase |= reloadable && !canvas;
        self.view_geometry |= reloadable && !canvas;
        self.reloadable = reloadable && !canvas;
        self.enabled || resident || self.view_geometry || selection::fold_env(plan)
    }

    pub(crate) fn reports_owners(self) -> bool {
        self.enabled || self.reloadable
    }

    pub(crate) fn samples_bands(self) -> bool {
        self.reloadable || self.chain || self.owner_band()
    }

    pub(super) fn owner_band(self) -> bool {
        self.insets.reserved || self.vertical_edge() || self.sidebar || self.keyboard_guide
    }

    pub(super) fn vertical_edge(self) -> bool {
        self.vertical_bar || self.bar_width
    }
}

pub(super) fn fitted_routes(specs: &[(u32, Vec<String>)]) -> impl Iterator<Item = u32> + '_ {
    specs
        .iter()
        .filter(|(_, stops)| stops.iter().any(|stop| stop == "fit-content"))
        .map(|(route, _)| *route)
}

pub(crate) fn owner_policy(plan: &exact_plan::Plan) -> OwnerPolicy {
    use exact_schema::{safe_area, PropId, StyleId};
    let has = |prop| selection::native_property(plan, &[prop]);
    let listens = |event| selection::listens(plan, event);
    let widget = selection::property_values(plan, PropId::InteractiveWidget)
        .next()
        .and_then(|code| selection::literal_string(plan, code));
    let insets = selection::inset_readers::inset_readers(plan);
    let hatch = |name: &str| {
        insets.routed
            && selection::property_values(plan, PropId::Hatch)
                .any(|code| selection::literal_string(plan, code) == Some(name))
    };
    let arrangement = hatch("arranged-panes");
    let inspector = selection::attached_inspectors(plan);
    let split_sidebar = !plan.route_splits.is_empty()
        && exact_apple_stamp::classify::unlinked_sidebar(plan).is_some();
    let split_detail_bar = selection::split_detail_bar(plan);
    let keyboard_reader = exact_core_plan::geometry_keyboard(plan);
    let owner_keyboard = inspector
        || insets.routed
            && (selection::uikit_search(plan)
                || plan.bindings.iter().any(|b| b.is_style(StyleId::SafeArea)));
    let chain = selection::native_chain(plan);
    let bar_width = exact_core_plan::geometry_bar(plan)
        || selection::style_reads(plan, |_, _, s| {
            exact_kernel_style::style::env::reads_bar_inset(s)
        });
    let (vertical_bar, sidebar) = exact_core_plan::geometry_chrome(plan);
    let scroll_drag_start = exact_core_plan::scroll_drags(plan);
    let element_scroll = exact_core_link::plan_uses_element_scroll(plan);
    // A drag listener must recognize the app's animation even without a scrollend handler.
    let track_requests = scroll_drag_start
        && (element_scroll
            || selection::native_property(plan, &[PropId::ScrollTop, PropId::ScrollLeft]));
    OwnerPolicy {
        chain,
        insets,
        reloadable: false,
        bar_width,
        bar_guide: exact_core_plan::geometry_bar_guide(plan),
        vertical_bar,
        sidebar,
        accessory_environment: selection::accessory_environment(plan),
        size_classes: selection::size_classes(plan),
        view_geometry: exact_core_plan::geometry_view(plan)
            || selection::view_region_styles(plan)
            || selection::readable_rows(plan),
        arrangement,
        route_bar: hatch("navigation-bar"),
        edge_bar: selection::scroll_edge_bar(plan),
        scroll_policy: selection::native_property(plan, &safe_area::SCROLL_PROPERTIES),
        scroll_content_inset: has(PropId::ScrollContentInset),
        controller_margins: has(PropId::RespectsSystemMinimumLayoutMargins)
            || selection::style_reads(plan, |id, _, s| {
                id == StyleId::SafeArea as u16 && s.starts_with("controller ")
            }),
        view_margins: selection::native_property(plan, &safe_area::MARGIN_PROPERTIES),
        // UIKit extends the detail under the primary and supplies its safe area.
        enabled: plan.route_splits.iter().any(|s| s.max_pane > s.min_pane)
            || plan.pane_slots().next().is_some()
            || chain
            || bar_width
            || vertical_bar
            || sidebar
            || split_sidebar
            || split_detail_bar
            || exact_core_link::plan_uses_sidebar_content(plan)
            || arrangement
            || widget.is_some()
            || insets.controller
            || owner_keyboard
            || keyboard_reader
            // Fitted sheets need the controller's safe area before their content resizes.
            || fitted_routes(&route_detent_specs(plan)).next().is_some()
            || exact_core_plan::native_tables::page_stops(plan).any(|(_, words)| words.iter().any(|word| word == "fit-content")),
        document_regions: insets.regions
            || selection::style_reads(plan, |_, _, s| selection::reads_layout_region(s)),
        owner_keyboard: owner_keyboard || keyboard_reader,
        keyboard_guide: exact_core_plan::geometry_keyboard_guide(plan),
        keyboard_tracking: exact_core_plan::geometry_keyboard_tracking(plan),
        inspector,
        split_sidebar,
        split_detail_bar,
        search_controls: selection::search_controls(plan),
        search_tokens: exact_core_plan::search_tokens(plan),
        search_detail: owner_keyboard && has(PropId::SearchResultsPlacement),
        scroll_phase: exact_core_plan::geometry_scroll_phase(plan),
        scroll_geometry: selection::geometry_scroll(plan),
        scroll_indicators: selection::scroll_indicators(plan),
        scroll_drag_start,
        scroll_drag_end: selection::scroll_drag_end(plan),
        snap_changes: exact_core_plan::snap_changes(plan),
        scroll_status: selection::scroll_status(plan),
        status_bar_ports: arrangement || super::super::multiple_ports(plan),
        sibling_scrolls: super::super::sibling_scrolls(plan),
        scroll_changes: listens(exact_plan::EventKind::Scroll),
        list_strip: exact_core_plan::lists::uses_strip(plan),
        scroll_completion: listens(exact_plan::EventKind::Scrollend)
            || exact_core_plan::lists::places(plan)
            || exact_core_plan::snap_changes(plan)
            || exact_core_plan::presentation::has_swipe_toggles(plan)
            || track_requests,
        reorder_credit: insets.scroll_credit && has(PropId::ReorderFor),
        section_reorder: exact_core_plan::lists::uses_section_reorder(plan),
        element_scroll,
        resize_end: exact_core_plan::any_command(plan, |name, n| {
            name == "scrollIntoView" && n == 4
        }),
        smooth_end: selection::smooth_end_reveal(plan),
        smooth_row: selection::smooth_row_reveal(plan),
        keep_height: owner_keyboard
            || (insets.routed && keyboard_reader)
            || matches!(widget, Some("overlays-content" | "resizes-visual")),
    }
}
