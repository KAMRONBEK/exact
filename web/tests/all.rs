//! The web compiler's integration tests. Each file is a module here; run one with
//! `cargo test -p exact-static-web --test all <module>::`.

/// Files that the library's tests also include read their ratchets through this path.
#[path = "support/ratchets.rs"]
mod recorded;

#[path = "account_admission.rs"]
mod account_admission;
#[path = "authored_data.rs"]
mod authored_data;
#[path = "back_hint.rs"]
mod back_hint;
#[path = "baked_arrangement.rs"]
mod baked_arrangement;
#[path = "bar.rs"]
mod bar;
#[path = "browser_fixture.rs"]
mod browser_fixture;
#[path = "caltrain-home.rs"]
mod caltrain_home;
#[path = "check_development.rs"]
mod check_development;
#[path = "clock.rs"]
mod clock;
#[path = "cold-entries.rs"]
mod cold_entries;
#[path = "collection.rs"]
mod collection;
#[path = "commit-window-drawing.rs"]
mod commit_window_drawing;
#[path = "control_differential.rs"]
mod control_differential;
#[path = "control_slice.rs"]
mod control_slice;
#[path = "declarative_routing_1209.rs"]
mod declarative_routing_1209;
#[path = "delivery.rs"]
mod delivery;
#[path = "delivery-cold-scroll.rs"]
mod delivery_cold_scroll;
#[path = "dialog_commands.rs"]
mod dialog_commands;
#[path = "dimensions.rs"]
mod dimensions;
#[path = "disabled_buttons.rs"]
mod disabled_buttons;
#[path = "draft.rs"]
mod draft;
#[path = "duo_lab_publication.rs"]
mod duo_lab_publication;
#[path = "dynamic_controls.rs"]
mod dynamic_controls;
#[path = "feed.rs"]
mod feed;
#[path = "finite_values.rs"]
mod finite_values;
#[path = "form.rs"]
mod form;
#[path = "grouped_list.rs"]
mod grouped_list;
#[path = "headings.rs"]
mod headings;
#[path = "height_drag.rs"]
mod height_drag;
#[path = "inherited_dials.rs"]
mod inherited_dials;
#[path = "kept_mutations.rs"]
mod kept_mutations;
#[path = "keyed-stack.rs"]
mod keyed_stack;
#[path = "list_decl.rs"]
mod list_decl;
#[path = "llp1184_regressions.rs"]
mod llp1184_regressions;
#[path = "llp1184_web_p1.rs"]
mod llp1184_web_p1;
#[path = "llp1184_web_p2.rs"]
mod llp1184_web_p2;
#[path = "mechanism_matrix.rs"]
mod mechanism_matrix;
#[path = "modal_derive.rs"]
mod modal_derive;
#[path = "mode_pins.rs"]
mod mode_pins;
#[path = "multi_window_1212.rs"]
mod multi_window_1212;
#[path = "native_control_repairs.rs"]
mod native_control_repairs;
#[path = "native_controls.rs"]
mod native_controls;
#[path = "no_evaluation.rs"]
mod no_evaluation;
#[path = "nodes.rs"]
mod nodes;
#[path = "omitted.rs"]
mod omitted;
#[path = "package_admission.rs"]
mod package_admission;
#[path = "pages.rs"]
mod pages;
#[path = "paint_edits.rs"]
mod paint_edits;
#[path = "pinned_modules.rs"]
mod pinned_modules;
#[path = "products.rs"]
mod products;
#[path = "refusals.rs"]
mod refusals;
#[path = "reply_mount.rs"]
mod reply_mount;
#[path = "request_adoption.rs"]
mod request_adoption;
#[path = "request_retirement_1247.rs"]
mod request_retirement_1247;
#[path = "resource_reuse.rs"]
mod resource_reuse;
#[path = "root.rs"]
mod root;
#[path = "root-assets.rs"]
mod root_assets;
#[path = "root-full.rs"]
mod root_full;
#[path = "root_height.rs"]
mod root_height;
#[path = "root-markup.rs"]
mod root_markup;
#[path = "root-multi.rs"]
mod root_multi;
#[path = "root-repeat.rs"]
mod root_repeat;
#[path = "root-route.rs"]
mod root_route;
#[path = "root-static.rs"]
mod root_static;
#[path = "root-submit.rs"]
mod root_submit;
#[path = "route_conformance.rs"]
mod route_conformance;
#[path = "route_requests.rs"]
mod route_requests;
#[path = "routed_items.rs"]
mod routed_items;
#[path = "routed_turn_differential.rs"]
mod routed_turn_differential;
#[path = "row-markup.rs"]
mod row_markup;
#[path = "run_time_dial.rs"]
mod run_time_dial;
#[path = "saves.rs"]
mod saves;
#[path = "scope_publications.rs"]
mod scope_publications;
#[path = "shadow.rs"]
mod shadow;
#[path = "source_state.rs"]
mod source_state;
#[path = "sources.rs"]
mod sources;
#[path = "sources-requests.rs"]
mod sources_requests;
#[path = "sources-status.rs"]
mod sources_status;
#[path = "state_inputs.rs"]
mod state_inputs;
#[path = "static_data_pages.rs"]
mod static_data_pages;
#[path = "svg_tint_components.rs"]
mod svg_tint_components;
#[path = "token_edits.rs"]
mod token_edits;
#[path = "token_shape.rs"]
mod token_shape;
#[path = "turn.rs"]
mod turn;
#[path = "turn-correctness.rs"]
mod turn_correctness;
#[path = "turn-journey.rs"]
mod turn_journey;
#[path = "tx_split_adoption.rs"]
mod tx_split_adoption;
#[path = "typed_fields.rs"]
mod typed_fields;
#[path = "value_projections.rs"]
mod value_projections;
#[path = "viewport.rs"]
mod viewport;
#[path = "viewport_copies.rs"]
mod viewport_copies;
#[path = "wprops.rs"]
mod wprops;
