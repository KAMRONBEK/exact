pub mod account_origin;
mod action;
use action::BuildAction;
pub use action::{embedded_delegate, embedded_swift, embedded_swift_for_sdk, EmbeddedSwift};
mod admission;
use admission::build_fix;
mod ahap;
pub mod appkit;
mod auth;
mod canvas;
pub mod clipboard;
pub mod delivery;
pub mod extensions;
pub mod haptics;
mod motion;
pub use motion::{motion_wire, timelines, NO_VIEW_TIMELINE};
pub mod native_session;
pub mod native_views;
mod sdui;
mod surface;
pub use surface::{
    apple_shaders, canvas_refusals, capture_folders, capture_links, drawn_selector, draws_with_gpu,
    given as given_to_surfaces, has_drawer, has_shader, hears_surfaces, linux_library,
    repairs as surface_repairs, surface_args_header, surface_editor, surface_platform,
    swift_hooks as surface_swift_hooks, web_module as web_surface_module, Given as GivenToSurfaces,
    WebModule as WebSurfaceModule, CAPTURE_HEADER, EDITOR_HEADER, MAC_SURFACE_TRAITS,
};
mod uniform;
pub use uniform::uniform_archive;
pub mod tvos;
mod world;
mod world_target;
pub use canvas::typecheck_caltrain_canvas_inputs;
pub(crate) use world::manifest_range;
pub use world::{
    check_collection_models, check_model_calls, check_worlds, default_world, downloads_models,
    emit_model_calls, link_swift_product, world_session_header, world_surface_selector,
    world_table_name,
};
pub use world_target::{build_macos_world_archive, build_target_world_archive_with_options};
pub mod button_metrics;
mod captured_inputs;
pub use captured_inputs::{emit_installers, CapturedInputs, LinkSelection};
#[cfg_attr(not(unix), path = "catalogue_remote.rs")]
mod catalogue;
mod core_archive;
mod core_product;
pub mod mac_store;
pub mod queries;
pub use core_product::{
    build_app_core, build_app_core_from, build_app_core_seed, build_core, build_core_seed,
    build_dev_device, build_observed_pair, build_path, build_simulator_app,
    build_target_core_archive, build_tier2, core_archive_recipe, link_wall_clock, select_code,
    CoreArchivePlan,
};
pub mod dev_host;
pub mod images;
pub mod module_pack;
pub use images::{
    emit_edges, image_loader_swift, plan_uses_image_load, uses_image_data, ImageEvents,
};
mod origin;
pub use origin::{
    admit_ios_collection, admit_ios_revision, admit_ordinary, collection_declaration_range,
};
mod linked;
mod list_placement;
mod moments;
pub use moments::link as link_moments;
mod origin_product;
pub use origin_product::{
    build as build_origin_product, build_probe as build_origin_probe,
    build_target_origin_archive_with_options, fonts as origin_fonts,
    identifiers as origin_identifiers, origin_session_links, target_flags as origin_flags,
};
mod app_bytecode;
pub mod app_code;
pub use app_bytecode::{
    admit_account_actor, admit_kept, admit_release_sockets, resolve as resolve_app_bytecode,
};

pub mod actor;

mod drag_files;
pub use drag_files::emit_drag_files;
pub use exact_apple_stamp::drag_files::{drag_reads, stage_file_reads};
mod http_links;
pub use http_links::{
    app_direct, app_download, app_http, app_socket, app_upload, emit_library_background_run_call,
    http_reader_link, library_streams_header, APP_DOWNLOAD_HEADER, APP_DOWNLOAD_STUB,
    APP_HTTP_HEADER, APP_HTTP_STUB, APP_SOCKET_HEADER, APP_SOCKET_STUB, APP_UPLOAD_HEADER,
    APP_UPLOAD_STUB, LIBRARY_BG_OP_STUB, LIBRARY_HTTP_HEADER, LIBRARY_HTTP_STUB,
    LIBRARY_SERVICES_HEADER, LIBRARY_SERVICES_STUB, LIBRARY_SOCKETS_HEADER, LIBRARY_SOCKETS_STUB,
    LIBRARY_STREAMS_STUB, LIBRARY_TRANSFERS_APP_DELEGATE, LIBRARY_TRANSFERS_STUB,
    LIBRARY_TRANSFER_WAKE_HEADER,
};

pub(crate) mod activities;
pub mod hover_look;
pub mod measured;
mod page;
mod products;
pub mod range_frames;
pub mod scroll_clip;
pub mod scroll_zoom;
pub mod text_language;
mod text_size_limit;
pub(crate) use products::build_preparing;
use products::{app_product, app_product_at};
pub use products::{
    build, build_app, build_app_from, build_image_field_probe, build_resident, build_resident_from,
    compile_app, compile_app_from, product_directory, Options, Product,
};
mod paths;
use paths::{cargo_home, list_fixtures, source_paths, SwiftFiles};
pub mod prebuilt;
mod publication;
pub mod reader;
mod scene_headers;
mod secrets;
pub use secrets::{app_secrets, check_secret_owner, keeps_secrets};
mod session_archive;
pub(crate) mod widgets;
use session_archive::SessionArchive;
pub use widgets::tools::lower as lower_app_intents;
mod push_answers;
pub(crate) mod share_target;
pub use share_target::check_handler as check_share_handler;
pub(crate) mod sharing;
mod swift_flags;
mod swift_link;
pub(crate) mod watch;
#[cfg(test)]
use launch_link_tests::plist;
pub use paths::{build_scroll_only_automation_seed, catalogue_archive, fold_sdk_source};
pub use publication::{build_app_with_launch_audit, origin_development_sites, outcome, worlds};
use publication::{launch_link, write_pretty};
pub use scene_headers::scene_headers;
pub(crate) use swift_flags::swift_args;
use swift_flags::*;
pub(crate) use swift_hooks::bridge_events;
pub use swift_hooks::window_hooks::{
    emit_activity_hooks, emit_fitted_axis, emit_fold_hooks, SCROLL_EDGE_HOOKS,
};
pub use swift_hooks::{
    emit_image_loader_hooks, emit_row_raster_list_links, emit_slider_limits, font_leading_swift,
    frame_layer_hook, length_override, scene_catalogue, standalone_search_hooks, text_input_hints,
    GESTURE_BRIDGE_C_HEADER, HEADER_SELECTION, TEXT_INPUT_ALIGNMENT, TEXT_INPUT_DIRECTION,
    TIER2_TEXT_C_HEADER, TRANSFORM_FRAME_VIEW_HOOK, WORKER_ENGINE_C_HEADER,
};
pub use swift_link::compile_macos_release;
pub use watch::compile as compile_watch;
pub mod resident;
pub mod seed_patches;
pub mod sounds;
pub mod streams;
mod system_colours;
pub use system_colours::{emit_backdrop_colours, emit_platform_paint};
mod vectors;
pub mod wakelock;
pub mod wall_clock;

#[cfg(all(test, target_os = "macos"))]
mod extension_tests;
